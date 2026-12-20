//! Simulated Zigbee devices: they answer ZDO and ZCL like real ones, act on commands and report
//! attributes the way they were configured to.

mod hook;
mod motion;
mod ota;
mod presets;
mod report;
mod tuya;
mod values;
mod zcl;
mod zdo;

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use tokio::time::Instant;
use zigbee_primitives::{Ieee, Key, NodeId};
use zigbee_zcl::{Direction, Frame, Value};
use zigbee_zdo::Binding;

use crate::mesh::Addressing;
use crate::ncp::ReportTiming;
use hook::Hook;
pub use hook::{Answer, Command};
use motion::Motion;
use ota::OtaDownload;
pub use ota::SimFirmware;
use report::{Reporting, ReportingKey};
pub use tuya::TuyaValue;
use zcl::{Scene, ScheduleDay};
pub(crate) use zdo::zdo_reply;

/// The attributes of a server cluster.
pub type Attributes = BTreeMap<u16, Value>;

/// One endpoint of a simulated device.
#[derive(Debug, Clone, Default)]
pub struct SimEndpoint {
    /// Endpoint number.
    pub endpoint: u8,
    /// Application profile.
    pub profile_id: u16,
    /// Device id.
    pub device_id: u16,
    /// Server clusters and their attribute values.
    pub servers: BTreeMap<u16, Attributes>,
    /// Client clusters.
    pub clients: Vec<u16>,
    /// The manufacturer code of the attributes that need one, by (cluster, attribute).
    pub manufacturer_codes: BTreeMap<(u16, u16), u16>,
}

/// A simulated device.
#[derive(Debug, Clone)]
pub struct SimDevice {
    /// IEEE address.
    pub ieee: Ieee,
    /// A router (true) or an end device.
    pub router: bool,
    /// The receiver is off when idle (a sleepy end device). It still hears everything until
    /// [`Simulator::sleep`](crate::Simulator::sleep).
    pub sleepy: bool,
    /// Does not request a unique link key after joining (pre-Zigbee 3.0).
    pub legacy: bool,
    /// Joins only with this install code key.
    pub install_code_key: Option<Key>,
    /// Manufacturer code in the node descriptor.
    pub manufacturer_code: u16,
    /// Endpoints.
    pub endpoints: Vec<SimEndpoint>,
    /// Link quality the coordinator hears it at.
    pub lqi: u8,
    /// Signal strength the coordinator hears it at.
    pub rssi: i8,
    /// Join when the network opens (a powered-on device in pairing mode).
    pub pairing: bool,
    /// Its firmware, for devices that take OTA upgrades (an OTA Upgrade client cluster).
    pub firmware: Option<SimFirmware>,
    /// The router it joins through: the only one in its range. `None`: the coordinator, or any
    /// open router.
    pub parent: Option<Ieee>,
    /// How often it asks its parent for frames while it sleeps. `None`: only when it has
    /// something to send.
    pub long_poll: Option<Duration>,
    /// How long a cover takes from open to closed.
    pub travel_time: Duration,
    /// The Tuya datapoints of a device with the cluster 0xEF00.
    pub datapoints: BTreeMap<u8, TuyaValue>,
    hooks: Vec<Hook>,
}

/// What a joined device remembers.
#[derive(Debug, Default)]
pub(crate) struct DeviceState {
    pub bindings: Vec<Binding>,
    pub reporting: HashMap<ReportingKey, Reporting>,
    /// Sequence number of the frames it sends on its own.
    pub seq: u8,
    /// Enrolled in an IAS zone.
    pub ias_enrolled: bool,
    ota: Option<OtaDownload>,
    /// Group names by (endpoint, group).
    pub groups: BTreeMap<(u8, u16), String>,
    scenes: BTreeMap<(u8, u16, u8), Scene>,
    motions: HashMap<ReportingKey, Motion>,
    /// When an endpoint switches itself off.
    off_at: HashMap<u8, Instant>,
    /// The brightness an endpoint had before it was dimmed off.
    last_level: HashMap<u8, f64>,
    schedule: BTreeMap<(u8, u8), ScheduleDay>,
    tuya_seq: u16,
}

impl DeviceState {
    /// The endpoints in `group`.
    pub fn endpoints_in(&self, group: u16) -> Vec<u8> {
        let members = self.groups.keys().filter(|(_, g)| *g == group);
        members.map(|(endpoint, _)| *endpoint).collect()
    }

    fn next_seq(&mut self) -> u8 {
        self.seq = self.seq.wrapping_add(1);
        self.seq
    }
}

/// An APS frame between the coordinator and a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outgoing {
    /// Profile.
    pub profile: u16,
    /// Cluster.
    pub cluster: u16,
    /// Source endpoint.
    pub source_endpoint: u8,
    /// Destination endpoint.
    pub destination_endpoint: u8,
    /// APS payload.
    pub payload: Vec<u8>,
}

/// Where a device is and what time it is there.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Context {
    pub now: Instant,
    pub nwk: NodeId,
    pub coordinator: Ieee,
    pub timing: ReportTiming,
}

/// Whom a device sends a frame to on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    Coordinator,
    Device(Ieee),
    Group(u16),
}

/// What a device does later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Task {
    /// A transition of an attribute ends.
    Settle(ReportingKey),
    /// A report may be due.
    Report(ReportingKey),
    /// An endpoint's on time may be over.
    SwitchOff(u8),
    /// Ask the coordinator for work (Poll Control).
    CheckIn(u8),
}

/// What a device does with a frame, or on its own.
#[derive(Debug, Default)]
pub(crate) struct Reaction {
    /// Answers to the sender.
    pub replies: Vec<Outgoing>,
    /// Frames it sends besides that: reports, commands to its bindings.
    pub sends: Vec<(Target, Outgoing)>,
    pub tasks: Vec<(Duration, Task)>,
    /// A sleeping device keeps listening this long (zero: sleeps at once).
    pub listen: Option<Duration>,
    /// It leaves the network; `true`: and comes back.
    pub leave: Option<bool>,
}

impl SimDevice {
    /// The endpoint numbered `endpoint`.
    pub fn endpoint(&self, endpoint: u8) -> Option<&SimEndpoint> {
        self.endpoints.iter().find(|e| e.endpoint == endpoint)
    }

    /// The endpoint numbered `endpoint`, to change it.
    pub fn endpoint_mut(&mut self, endpoint: u8) -> Option<&mut SimEndpoint> {
        self.endpoints.iter_mut().find(|e| e.endpoint == endpoint)
    }

    /// The first endpoint with the server cluster `cluster`.
    fn endpoint_with(&self, cluster: u16) -> Option<u8> {
        let found = (self.endpoints.iter()).find(|e| e.servers.contains_key(&cluster));
        found.map(|e| e.endpoint)
    }

    /// Handle a frame; `refuse`: answer it with this error status.
    pub(crate) fn handle(
        &mut self,
        state: &mut DeviceState,
        cx: &Context,
        to: Addressing,
        out: &Outgoing,
        refuse: Option<u8>,
    ) -> Reaction {
        if out.destination_endpoint == 0 {
            self.handle_zdo(state, cx, to, out, refuse)
        } else {
            self.handle_zcl(state, cx, to, out, refuse)
        }
    }

    pub(crate) fn run_task(
        &mut self,
        state: &mut DeviceState,
        cx: &Context,
        task: Task,
    ) -> Reaction {
        match task {
            Task::Settle(key) => self.end_motion(state, cx, key),
            Task::Report(key) => {
                self.settle(state, cx.now);
                self.report_if_due(state, cx, key)
            }
            Task::SwitchOff(endpoint) => self.switch_off(state, cx, endpoint),
            Task::CheckIn(endpoint) => self.check_in(state, cx, endpoint),
        }
    }

    /// A cluster command to everything bound to `endpoint`'s cluster: a button press.
    /// `direction` is the role the device has in it.
    pub(crate) fn send_command(
        &self,
        state: &mut DeviceState,
        cx: &Context,
        (endpoint, cluster): (u8, u16),
        (direction, command, payload): (Direction, u8, Vec<u8>),
    ) -> Reaction {
        let frame = Frame::cluster(direction, state.next_seq(), command, payload);
        Reaction {
            sends: self.to_bindings(state, cx, (endpoint, cluster), &frame),
            ..Reaction::default()
        }
    }

    fn profile_of(&self, endpoint: u8) -> u16 {
        let profile = self.endpoint(endpoint).map(|e| e.profile_id);
        profile.unwrap_or(zigbee_zcl::PROFILE_HOME_AUTOMATION)
    }
}
