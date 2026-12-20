//! ZCL frames to a device: the global commands, and the cluster commands by cluster.

mod color;
mod cover;
mod global;
mod groups;
mod level;
mod misc;
mod on_off;
mod scenes;
mod thermostat;

use std::time::Duration;

use zigbee_primitives::wire::Reader;
use zigbee_zcl::foundation::{self, Global};
use zigbee_zcl::{Direction, Frame, FrameType, Header, attr, cluster_id, status};

use super::values::{number, same_type};
use super::{Command, Context, DeviceState, Outgoing, Reaction, SimDevice, Target, tuya};
use crate::mesh::Addressing;
pub(super) use scenes::Scene;
pub(super) use thermostat::ScheduleDay;

/// The coordinator's endpoint for what a device sends it without a binding.
const COORDINATOR_ENDPOINT: u8 = 1;

/// A transition time of the ZCL, in tenths of a second.
fn tenths(t: u16) -> Duration {
    // 0xFFFF: the device's own choice
    let t = if t == 0xFFFF { 0 } else { t };
    Duration::from_millis(u64::from(t) * 100)
}

/// The time a change by `distance` takes at `rate` per second.
fn at_rate(distance: f64, rate: f64) -> Duration {
    Duration::try_from_secs_f64(distance.abs() / rate.max(1.0)).unwrap_or(Duration::MAX)
}

/// A cluster command being carried out.
struct Call<'a> {
    device: &'a mut SimDevice,
    state: &'a mut DeviceState,
    cx: &'a Context,
    endpoint: u8,
    cluster: u16,
    command: u8,
    /// Commands it is answered with instead of a default response.
    replies: Vec<(u8, Vec<u8>)>,
    reaction: Reaction,
}

impl Call<'_> {
    /// An attribute of the same endpoint as a number.
    fn get(&self, cluster: u16, attribute: u16) -> Option<f64> {
        let ep = self.device.endpoint(self.endpoint)?;
        number(ep.servers.get(&cluster)?, attribute)
    }

    fn has(&self, cluster: u16) -> bool {
        let ep = self.device.endpoint(self.endpoint);
        ep.is_some_and(|e| e.servers.contains_key(&cluster))
    }

    /// Set a numeric attribute and report it; nothing happens when the device doesn't have it.
    fn set(&mut self, cluster: u16, attribute: u16, v: f64) {
        let ep = self.device.endpoint(self.endpoint);
        let slot = ep.and_then(|e| e.servers.get(&cluster)?.get(&attribute));
        let Some(value) = slot.map(|slot| same_type(slot, v)) else {
            return;
        };
        let key = (self.endpoint, cluster, attribute);
        let reaction = self.device.change(self.state, self.cx, key, value);
        self.reaction.merge(reaction);
    }

    /// Move a numeric attribute of the command's cluster to `to`.
    fn go(&mut self, attribute: u16, to: f64, duration: Duration) {
        self.go_in(self.cluster, attribute, to, duration, false);
    }

    fn go_in(&mut self, cluster: u16, attribute: u16, to: f64, duration: Duration, off: bool) {
        let key = (self.endpoint, cluster, attribute);
        let at = (&mut *self.state, self.cx);
        let reaction = self.device.move_to(at, key, to, duration, off);
        self.reaction.merge(reaction);
    }

    fn stop(&mut self) {
        let (endpoint, cluster) = (self.endpoint, self.cluster);
        let reaction = self.device.stop(self.state, self.cx, endpoint, cluster);
        self.reaction.merge(reaction);
    }

    fn reply(&mut self, command: u8, payload: Vec<u8>) {
        self.replies.push((command, payload));
    }

    fn is_on(&self) -> bool {
        self.get(cluster_id::ON_OFF, attr::on_off::ON_OFF) != Some(0.0)
    }

    /// The level and color commands that leave a lamp alone while it is off: the cluster's
    /// options, as the two optional bytes at the end of the command override them.
    fn ignored_while_off(&self, options: u16, r: &mut Reader<'_>) -> bool {
        const EXECUTE_IF_OFF: u8 = 0x01;
        let mask = r.u8().unwrap_or(0);
        let overridden = r.u8().unwrap_or(0);
        let configured = self.get(self.cluster, options).unwrap_or(0.0) % 2.0 == 1.0;
        let execute = if mask & EXECUTE_IF_OFF != 0 {
            overridden & EXECUTE_IF_OFF != 0
        } else {
            configured
        };
        !execute && !self.is_on()
    }

    /// Carry out the command: its status for the default response.
    fn run(&mut self, payload: &[u8]) -> u8 {
        let r = &mut Reader::new(payload);
        let result = match self.cluster {
            cluster_id::ON_OFF => self.on_off(r),
            cluster_id::LEVEL_CONTROL => self.level(r),
            cluster_id::COLOR_CONTROL => self.color(r),
            cluster_id::WINDOW_COVERING => self.cover(r),
            cluster_id::THERMOSTAT => self.thermostat(r),
            cluster_id::GROUPS => self.groups(r),
            cluster_id::SCENES => self.scenes(r),
            tuya::CLUSTER => {
                let (status, replies) =
                    (self.device).handle_tuya(self.state, self.command, payload);
                self.replies = replies;
                Ok(status)
            }
            _ => self.misc(r),
        };
        result.unwrap_or(status::MALFORMED_COMMAND)
    }
}

/// The frame a device answers, and how.
struct Request<'a> {
    out: &'a Outgoing,
    header: Header,
    unicast: bool,
}

impl Request<'_> {
    fn reply(&self, mut frame: Frame) -> Outgoing {
        frame.header.manufacturer = self.header.manufacturer;
        frame.header.disable_default_response = true;
        Outgoing {
            profile: self.out.profile,
            cluster: self.out.cluster,
            source_endpoint: self.out.destination_endpoint,
            destination_endpoint: self.out.source_endpoint,
            payload: frame.encode(),
        }
    }

    fn global(&self, body: &Global) -> Outgoing {
        let direction = self.header.direction.reverse();
        let seq = self.header.seq;
        self.reply(Frame::global(
            direction,
            seq,
            body.command_id(),
            body.encode(),
        ))
    }

    /// The default response: always for an error, for success only when it is wanted, and never
    /// to a frame sent to many.
    fn default_response(&self, status: u8) -> Option<Outgoing> {
        let wanted = status != status::SUCCESS || !self.header.disable_default_response;
        let is_one = self.header.frame_type == FrameType::Global
            && self.header.command == foundation::id::DEFAULT_RESPONSE;
        (self.unicast && wanted && !is_one).then(|| {
            self.global(&Global::DefaultResponse {
                command: self.header.command,
                status,
            })
        })
    }
}

impl SimDevice {
    pub(super) fn handle_zcl(
        &mut self,
        state: &mut DeviceState,
        cx: &Context,
        to: Addressing,
        out: &Outgoing,
        refuse: Option<u8>,
    ) -> Reaction {
        let mut reaction = Reaction::default();
        let Ok(frame) = Frame::parse(&out.payload) else {
            return reaction;
        };
        let request = Request {
            out,
            header: frame.header,
            unicast: to == Addressing::Unicast,
        };
        let (endpoint, cluster) = (out.destination_endpoint, out.cluster);
        let Some(ep) = self.endpoint(endpoint) else {
            return reaction;
        };
        let served = ep.servers.contains_key(&cluster);
        let used = ep.clients.contains(&cluster);
        if frame.header.direction == Direction::ServerToClient {
            if frame.header.frame_type == FrameType::Cluster {
                let status = refuse.unwrap_or(if used {
                    status::SUCCESS
                } else {
                    status::UNSUPPORTED_CLUSTER
                });
                return self.handle_server_command(state, &request, &frame, status);
            }
            return reaction;
        }
        if let Some(status) = refuse.or((!served).then_some(status::UNSUPPORTED_CLUSTER)) {
            reaction.replies.extend(request.default_response(status));
            return reaction;
        }
        self.settle(state, cx.now);
        match frame.header.frame_type {
            FrameType::Global => self.handle_global(state, cx, &request, &frame.payload),
            FrameType::Cluster => self.handle_command(state, cx, &request, &frame.payload),
        }
    }

    /// A command to one of the device's client clusters: an answer of the OTA server.
    fn handle_server_command(
        &mut self,
        state: &mut DeviceState,
        request: &Request<'_>,
        frame: &Frame,
        status: u8,
    ) -> Reaction {
        let mut reaction = Reaction::default();
        let ota = request.out.cluster == cluster_id::OTA_UPGRADE && status == status::SUCCESS;
        let next =
            (ota.then(|| self.handle_ota(state, frame.header.command, &frame.payload))).flatten();
        match next {
            Some((command, payload)) => {
                let seq = state.next_seq();
                let frame = Frame::cluster(Direction::ClientToServer, seq, command, payload);
                let mut out = request.reply(frame);
                // the default response is how a server refuses one of these
                if let Some(control) = out.payload.first_mut() {
                    *control &= !0x10;
                }
                reaction.replies.push(out);
            }
            None => reaction.replies.extend(request.default_response(status)),
        }
        reaction
    }

    fn handle_command(
        &mut self,
        state: &mut DeviceState,
        cx: &Context,
        request: &Request<'_>,
        payload: &[u8],
    ) -> Reaction {
        let (endpoint, cluster) = (request.out.destination_endpoint, request.out.cluster);
        let command = Command {
            endpoint,
            manufacturer: request.header.manufacturer,
            command: request.header.command,
            payload,
        };
        let (status, replies, mut reaction) =
            if let Some((answer, changed)) = self.run_hooks(cluster, &command) {
                let mut reaction = Reaction::default();
                for attribute in changed {
                    reaction.merge(self.report(state, cx, (endpoint, cluster, attribute)));
                }
                (answer.status, answer.reply, reaction)
            } else {
                let mut call = Call {
                    device: self,
                    state,
                    cx,
                    endpoint,
                    cluster,
                    command: command.command,
                    replies: Vec::new(),
                    reaction: Reaction::default(),
                };
                let status = call.run(payload);
                (status, call.replies, call.reaction)
            };
        if replies.is_empty() {
            reaction.replies.extend(request.default_response(status));
        } else if request.unicast {
            let direction = Direction::ServerToClient;
            let frames = replies.into_iter().map(|(command, payload)| {
                request.reply(Frame::cluster(
                    direction,
                    request.header.seq,
                    command,
                    payload,
                ))
            });
            reaction.replies.extend(frames);
        }
        reaction
    }

    /// A cluster command to the coordinator, bound or not.
    pub(super) fn to_coordinator(
        &self,
        state: &mut DeviceState,
        (endpoint, cluster): (u8, u16),
        (direction, command, payload): (Direction, u8, Vec<u8>),
    ) -> Reaction {
        let frame = Frame::cluster(direction, state.next_seq(), command, payload);
        let out = Outgoing {
            profile: self.profile_of(endpoint),
            cluster,
            source_endpoint: endpoint,
            destination_endpoint: COORDINATOR_ENDPOINT,
            payload: frame.encode(),
        };
        Reaction {
            sends: vec![(Target::Coordinator, out)],
            ..Reaction::default()
        }
    }
}
