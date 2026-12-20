//! The simulated network and its devices, seen from where a coordinator's firmware stands:
//! without a serial protocol in between. The protocols are tested by the adapters that speak
//! them.

mod clusters;
mod devices;
mod groups;
mod network;
mod reports;

use std::time::Duration;

use zigbee_primitives::{ExtPanId, Ieee, Key};
use zigbee_zcl::foundation::{Global, ReportingConfig};
use zigbee_zcl::{Direction, Frame, FrameType, PROFILE_HOME_AUTOMATION, Value};
use zigbee_zdo::{BindTarget, Binding, Body, Message};

use crate::mesh::{Confirm, Delivery, HostEvent, MeshEvent, SimNetwork};
use crate::ncp::Connection;
use crate::{Addressing, Outgoing, SimConfig, SimDevice, Simulator};

const A: Ieee = Ieee(0xA1);
const B: Ieee = Ieee(0xB2);
const COORDINATOR: Ieee = Ieee(0xC0);
/// Longer than an answer takes, shorter than the timers of the tests.
const ANSWER: Duration = Duration::from_millis(100);

/// A coordinator with an open network. Its clock is the test's paused one.
struct Host {
    sim: Simulator,
    connection: Connection,
    seq: u8,
    /// What came in and no request took as its answer.
    seen: Vec<MeshEvent>,
}

impl Host {
    /// `devices` are in the network already.
    async fn new(devices: Vec<SimDevice>) -> Host {
        Host::with(SimConfig {
            devices,
            ..SimConfig::default()
        })
        .await
    }

    async fn with(config: SimConfig) -> Host {
        let sim = Simulator::new(SimConfig {
            ieee: COORDINATOR,
            ..config
        });
        let connection = Connection::new(&sim);
        {
            let mesh = &mut connection.lock().mesh;
            mesh.form(SimNetwork {
                channel: 11,
                pan_id: 0x1A62,
                extended_pan_id: ExtPanId(1),
                nwk_update_id: 0,
                channel_mask: 1 << 11,
                network_key: Key([1; 16]),
                key_sequence: 0,
                tc_root: Key([2; 16]),
                frame_counter: 0,
            });
            mesh.allow_joins = true;
            mesh.well_known_ok = true;
            mesh.permit(254);
        }
        let mut host = Host {
            sim,
            connection,
            seq: 0,
            seen: Vec::new(),
        };
        host.run(Duration::from_secs(1)).await;
        host.seen.clear();
        host
    }

    /// Let `time` pass.
    async fn run(&mut self, time: Duration) {
        let end = tokio::time::Instant::now() + time;
        while let Ok(event) = tokio::time::timeout_at(end, self.connection.next_event()).await {
            if let HostEvent::Mesh(event) = event.expect("connected") {
                self.seen.push(event);
            }
        }
    }

    fn nwk(&self, ieee: Ieee) -> u16 {
        let joined = self.sim.snapshot().joined;
        let found = joined.iter().find(|(i, _)| *i == ieee);
        found.expect("in the network").1
    }

    fn send(&mut self, ieee: Ieee, cluster: u16, frame: &Frame) {
        let (nwk, out) = (self.nwk(ieee), to_device(cluster, frame));
        let confirm = Confirm::Znp {
            endpoint: 1,
            trans_id: frame.header.seq,
        };
        self.connection.lock().mesh.send(nwk, out, confirm);
    }

    /// Send `frame` and wait `time` for its answer.
    async fn ask_within(
        &mut self,
        time: Duration,
        ieee: Ieee,
        cluster: u16,
        frame: &Frame,
    ) -> Option<Frame> {
        self.send(ieee, cluster, frame);
        self.run(time).await;
        let is_answer = |e: &MeshEvent| {
            answer_of(e).is_some_and(|(from, c, f)| {
                (from, c, f.header.seq) == (ieee, cluster, frame.header.seq)
                    && f.header.disable_default_response
            })
        };
        let at = self.seen.iter().position(is_answer)?;
        answer_of(&self.seen.remove(at)).map(|(_, _, f)| f)
    }

    fn next_seq(&mut self) -> u8 {
        // apart from the numbers the devices count up
        self.seq = (self.seq + 1) % 100;
        100 + self.seq
    }

    /// The status a device answers a cluster command with in its default response.
    async fn command(&mut self, ieee: Ieee, cluster: u16, command: u8, payload: &[u8]) -> u8 {
        let answer = self.request(ieee, cluster, command, payload).await;
        assert_eq!(answer.header.frame_type, FrameType::Global, "{answer:?}");
        answer.payload[1]
    }

    /// The command a device answers a cluster command with.
    async fn request(&mut self, ieee: Ieee, cluster: u16, command: u8, payload: &[u8]) -> Frame {
        let direction = Direction::ClientToServer;
        let frame = Frame::cluster(direction, self.next_seq(), command, payload.to_vec());
        let answer = self.ask_within(ANSWER, ieee, cluster, &frame).await;
        answer.expect("an answer")
    }

    /// A global command and the answer.
    async fn global(&mut self, ieee: Ieee, cluster: u16, command: &Global) -> Option<Global> {
        let frame = global_frame(self.next_seq(), command);
        let answer = self.ask_within(ANSWER, ieee, cluster, &frame).await?;
        Some(Global::decode(answer.header.command, &answer.payload).expect("a global answer"))
    }

    /// Bind a cluster of endpoint 1 to the coordinator.
    async fn bind(&mut self, ieee: Ieee, cluster: u16) {
        let target = BindTarget::Endpoint {
            ieee: COORDINATOR,
            endpoint: 1,
        };
        self.bind_to(ieee, cluster, target).await;
    }

    async fn bind_to(&mut self, ieee: Ieee, cluster: u16, target: BindTarget) {
        let binding = Binding {
            source: ieee,
            source_endpoint: 1,
            cluster,
            target,
        };
        let answer = self.zdo(ieee, Body::BindReq(binding)).await;
        assert_eq!(answer, Some(Body::BindRsp { status: 0 }));
    }

    /// A ZDO request and the answer.
    async fn zdo(&mut self, ieee: Ieee, body: Body) -> Option<Body> {
        let tsn = self.next_seq();
        let nwk = self.nwk(ieee);
        let (cluster, payload) = Message { tsn, body }.encode();
        let out = Outgoing {
            profile: zigbee_zdo::PROFILE_ID,
            cluster,
            source_endpoint: 0,
            destination_endpoint: 0,
            payload,
        };
        self.connection.lock().mesh.send(nwk, out, Confirm::None);
        self.run(ANSWER).await;
        let answer = |e: &MeshEvent| match e {
            MeshEvent::Incoming {
                ieee: from, out, ..
            } if *from == ieee && out.cluster == cluster | 0x8000 => {
                Message::parse(out.cluster, &out.payload).ok()
            }
            _ => None,
        };
        let answers = self.seen.iter().filter_map(answer);
        let mine = answers.filter(|m| m.tsn == tsn);
        mine.map(|m| m.body).next()
    }

    async fn configure_reporting(
        &mut self,
        ieee: Ieee,
        cluster: u16,
        (attribute, min, max): (u16, u16, u16),
        change: Value,
    ) {
        let config = ReportingConfig {
            attribute,
            data_type: change.data_type(),
            min_interval: min,
            max_interval: max,
            reportable_change: Some(change).filter(|c| !matches!(c, Value::Bool(_))),
        };
        let command = Global::ConfigureReporting(vec![config]);
        let answer = self.global(ieee, cluster, &command).await;
        assert!(
            matches!(&answer, Some(Global::ConfigureReportingResponse(r)) if r[0].status == 0),
            "{answer:?}"
        );
    }

    /// The attribute values reported since the last call.
    fn reports(&mut self) -> Vec<(u16, u16, Value)> {
        let mut reports = Vec::new();
        for event in std::mem::take(&mut self.seen) {
            let Some((_, cluster, frame)) = answer_of(&event) else {
                continue;
            };
            let global = (frame.header.frame_type == FrameType::Global)
                .then(|| Global::decode(frame.header.command, &frame.payload));
            if let Some(Ok(Global::ReportAttributes(values))) = global {
                reports.extend(values.into_iter().map(|(id, v)| (cluster, id, v)));
            }
        }
        reports
    }

    /// The cluster commands that came in since the last call: (cluster, command, payload).
    fn commands(&mut self) -> Vec<(u16, u8, Vec<u8>)> {
        let seen = std::mem::take(&mut self.seen);
        let frames = seen.iter().filter_map(answer_of);
        let commands = frames.filter(|(_, _, f)| f.header.frame_type == FrameType::Cluster);
        commands
            .map(|(_, cluster, f)| (cluster, f.header.command, f.payload))
            .collect()
    }

    /// How the frames sent since the last look ended.
    fn deliveries(&self) -> Vec<Delivery> {
        let sent = self.seen.iter().filter_map(|e| match e {
            MeshEvent::Sent { delivery, .. } => Some(*delivery),
            _ => None,
        });
        sent.collect()
    }

    fn number(&self, ieee: Ieee, cluster: u16, attribute: u16) -> Option<f64> {
        self.sim.attribute(ieee, 1, cluster, attribute)?.as_f64()
    }
}

fn to_device(cluster: u16, frame: &Frame) -> Outgoing {
    Outgoing {
        profile: PROFILE_HOME_AUTOMATION,
        cluster,
        source_endpoint: 1,
        destination_endpoint: 1,
        payload: frame.encode(),
    }
}

fn global_frame(seq: u8, command: &Global) -> Frame {
    let direction = Direction::ClientToServer;
    Frame::global(direction, seq, command.command_id(), command.encode())
}

/// The ZCL frame that came in: (device, cluster, frame).
fn answer_of(event: &MeshEvent) -> Option<(Ieee, u16, Frame)> {
    match event {
        MeshEvent::Incoming { ieee, out, .. } if out.profile == PROFILE_HOME_AUTOMATION => {
            Some((*ieee, out.cluster, Frame::parse(&out.payload).ok()?))
        }
        _ => None,
    }
}

/// How the frames the coordinator got were addressed.
fn addressed(events: &[MeshEvent], cluster: u16) -> Vec<Addressing> {
    let incoming = events.iter().filter_map(|e| match e {
        MeshEvent::Incoming { to, out, .. } if out.cluster == cluster => Some(*to),
        _ => None,
    });
    incoming.collect()
}
