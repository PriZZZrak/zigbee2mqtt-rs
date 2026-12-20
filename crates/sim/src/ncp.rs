//! The simulator: one simulated network behind the NCP family of your choice.

mod control;

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::{Mutex, MutexGuard};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::Instant;
use zigbee_primitives::{ExtPanId, Ieee, Key, NodeId};

use crate::deconz::DeconzFront;
use crate::device::{Outgoing, SimDevice, SimFirmware};
use crate::ezsp::EzspFront;
use crate::mesh::{Addressing, HostEvent, Mesh, SimNetwork};
use crate::znp::ZnpFront;

/// Which coordinator family the simulator plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimNcp {
    /// Silicon Labs EmberZNet over EZSP and ASH. `protocol` 13 is EmberZNet 7.4; 14 to 19 are
    /// 8.x.
    Ezsp {
        /// EZSP protocol version.
        protocol: u8,
    },
    /// Texas Instruments Z-Stack over ZNP.
    Znp {
        /// Product: 1 for Z-Stack 3.x.0 (CC2652), 2 for 3.0.x (CC2531).
        product: u8,
    },
    /// dresden elektronik deCONZ (a ConBee II).
    Deconz,
}

impl Default for SimNcp {
    fn default() -> Self {
        SimNcp::Ezsp { protocol: 13 }
    }
}

/// When a device reports an attribute whose reporting is configured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReportTiming {
    /// At every change, at once: the intervals and the reportable change don't matter. A test
    /// doesn't have to wait.
    #[default]
    EveryChange,
    /// As the reporting configuration says: not sooner than the minimum interval, for a change
    /// of at least the reportable change, and at the maximum interval in any case. Devices with
    /// Poll Control check in at their interval too.
    AsConfigured,
}

/// Simulator settings.
#[derive(Debug, Clone)]
pub struct SimConfig {
    /// The coordinator family and version.
    pub ncp: SimNcp,
    /// The coordinator's factory IEEE address.
    pub ieee: Ieee,
    /// The simulated devices.
    pub devices: Vec<SimDevice>,
    /// Delay before a device in pairing mode joins an open network.
    pub join_delay: Duration,
    /// Delay of every device reply.
    pub reply_delay: Duration,
    /// When devices report.
    pub reports: ReportTiming,
    /// Key table entries (EZSP).
    pub key_table_size: u16,
    /// Other networks in range, which an active scan hears.
    pub neighbors: Vec<SimNeighbor>,
}

/// Another network in range of the simulated coordinator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimNeighbor {
    /// Channel.
    pub channel: u8,
    /// PAN id.
    pub pan_id: u16,
    /// Extended PAN id.
    pub extended_pan_id: ExtPanId,
    /// Accepting joins.
    pub permit_joining: bool,
}

impl Default for SimConfig {
    fn default() -> Self {
        SimConfig {
            ncp: SimNcp::default(),
            ieee: Ieee(0x00_0D_6F_FF_FE_00_00_01),
            devices: Vec::new(),
            join_delay: Duration::from_millis(200),
            reply_delay: Duration::from_millis(20),
            reports: ReportTiming::default(),
            key_table_size: 12,
            neighbors: Vec::new(),
        }
    }
}

/// A point-in-time view for tests.
#[derive(Debug, Clone)]
pub struct SimSnapshot {
    /// The stored network, if any.
    pub network: Option<SimNetwork>,
    /// Joined devices and their network addresses.
    pub joined: Vec<(Ieee, NodeId)>,
    /// Bindings: (device, endpoint, cluster).
    pub bindings: Vec<(Ieee, u8, u16)>,
    /// Reporting configurations: (device, endpoint, cluster, attribute).
    pub reporting: Vec<(Ieee, u8, u16, u16)>,
    /// Group memberships: (device, endpoint, group).
    pub groups: Vec<(Ieee, u8, u16)>,
    /// Joining through the coordinator is open.
    pub permit_join: bool,
    /// Routers that accept joins.
    pub open_routers: Vec<Ieee>,
    /// The IEEE address the NCP reports (factory or written).
    pub ieee: Ieee,
    /// Link keys the NCP holds for individual devices.
    pub key_table: Vec<(Ieee, Key)>,
    /// IAS-enrolled devices.
    pub ias_enrolled: Vec<Ieee>,
    /// Firmware of the devices that take OTA upgrades.
    pub firmware: Vec<(Ieee, SimFirmware)>,
    /// Application endpoints the host registered (EZSP and ZNP).
    pub endpoints: Vec<u8>,
    /// Every unicast a device received from the coordinator, in order.
    pub received: Vec<(Ieee, Outgoing)>,
    /// Every group frame and broadcast the coordinator sent, in order.
    pub multicasts: Vec<(Addressing, Outgoing)>,
}

pub(crate) enum Front {
    Ezsp(EzspFront),
    Znp(ZnpFront),
    Deconz(DeconzFront),
}

impl Front {
    fn link_keys(&self) -> Vec<(Ieee, Key)> {
        let by_ieee = |keys: &std::collections::BTreeMap<Ieee, Key>| {
            keys.iter().map(|(i, k)| (*i, *k)).collect()
        };
        match self {
            Front::Ezsp(f) => f.key_table.values().copied().collect(),
            Front::Znp(f) => by_ieee(&f.link_keys),
            Front::Deconz(f) => by_ieee(&f.link_keys),
        }
    }
}

pub(crate) struct SimState {
    pub mesh: Mesh,
    pub front: Front,
}

/// An NCP simulator. State (the stored network, joined devices, bindings) survives host
/// reconnects, as an NCP's non-volatile memory survives resets.
#[derive(Clone)]
pub struct Simulator {
    state: Arc<Mutex<SimState>>,
}

impl fmt::Debug for Simulator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Simulator").finish_non_exhaustive()
    }
}

/// The simulator could not run.
#[derive(Debug, thiserror::Error)]
pub enum SimError {
    /// The host's link ended.
    #[error("host link closed: {0}")]
    Closed(String),
}

impl SimError {
    pub(crate) fn closed(why: impl Into<String>) -> SimError {
        SimError::Closed(why.into())
    }
}

/// One host connection being served.
pub(crate) struct Connection {
    sim: Simulator,
    number: u64,
}

impl Connection {
    pub fn new(sim: &Simulator) -> Connection {
        let number = sim.lock().mesh.connect();
        let sim = sim.clone();
        Connection { sim, number }
    }

    pub fn lock(&self) -> MutexGuard<'_, SimState> {
        self.sim.lock()
    }

    /// The next thing for the host, when it is due. Cancel safe: an event is taken only when
    /// this returns. An error: another connection took over, or the port was pulled out.
    pub async fn next_event(&self) -> Result<HostEvent, SimError> {
        let wake = self.lock().mesh.wake.clone();
        loop {
            let changed = wake.notified();
            tokio::pin!(changed);
            // registered before looking, so a change right after it isn't missed
            changed.as_mut().enable();
            let next = {
                let mut s = self.lock();
                if !s.mesh.is_connected(self.number) {
                    return Err(SimError::closed("disconnected"));
                }
                if let Some(event) = s.mesh.run_due(Instant::now()) {
                    return Ok(event);
                }
                s.mesh.next_at()
            };
            match next {
                Some(at) => tokio::select! {
                    () = changed => {}
                    () = tokio::time::sleep_until(at) => {}
                },
                None => changed.await,
            }
        }
    }
}

impl Simulator {
    /// A simulator with `config`'s devices, all powered on.
    pub fn new(config: SimConfig) -> Simulator {
        let front = match config.ncp {
            SimNcp::Ezsp { protocol } => {
                Front::Ezsp(EzspFront::new(protocol, config.key_table_size))
            }
            SimNcp::Znp { product } => Front::Znp(ZnpFront::new(product)),
            SimNcp::Deconz => Front::Deconz(DeconzFront::new()),
        };
        let mesh = Mesh::new(&config);
        Simulator {
            state: Arc::new(Mutex::new(SimState { mesh, front })),
        }
    }

    fn lock(&self) -> MutexGuard<'_, SimState> {
        self.state.lock()
    }

    /// Everything the simulator holds, for assertions.
    pub fn snapshot(&self) -> SimSnapshot {
        let s = self.lock();
        let mesh = &s.mesh;
        let joined = || mesh.joined.iter();
        let bindings = joined().flat_map(|(ieee, j)| {
            let bindings = j.state.bindings.iter();
            bindings.map(|b| (*ieee, b.source_endpoint, b.cluster))
        });
        let reporting = joined().flat_map(|(ieee, j)| {
            let keys = j.state.reporting.keys();
            keys.map(|(e, c, a)| (*ieee, *e, *c, *a))
        });
        let mut reporting: Vec<_> = reporting.collect();
        reporting.sort_unstable();
        let groups = joined().flat_map(|(ieee, j)| {
            let keys = j.state.groups.keys();
            keys.map(|(e, g)| (*ieee, *e, *g))
        });
        let enrolled = joined().filter(|(_, j)| j.state.ias_enrolled);
        let firmware = mesh.devices.iter();
        let firmware = firmware.filter_map(|(i, d)| Some((*i, d.firmware.clone()?)));
        SimSnapshot {
            network: mesh.network.clone(),
            joined: joined().map(|(i, j)| (*i, j.nwk)).collect(),
            bindings: bindings.collect(),
            reporting,
            groups: groups.collect(),
            permit_join: mesh.permit_open(),
            open_routers: mesh.open_routers(),
            ieee: mesh.ieee(),
            key_table: s.front.link_keys(),
            ias_enrolled: enrolled.map(|(i, _)| *i).collect(),
            firmware: firmware.collect(),
            endpoints: mesh.endpoints.iter().map(|e| e.endpoint).collect(),
            received: mesh.received.clone(),
            multicasts: mesh.multicasts.clone(),
        }
    }

    /// Serve one host connection over `io` until it ends. A new connection ends the one before.
    pub async fn serve<T>(&self, io: T) -> Result<(), SimError>
    where
        T: AsyncRead + AsyncWrite + Send + 'static,
    {
        let connection = Connection::new(self);
        let kind = match self.lock().front {
            Front::Ezsp(_) => 0,
            Front::Znp(_) => 1,
            Front::Deconz(_) => 2,
        };
        match kind {
            0 => crate::ezsp::serve(&connection, io).await,
            1 => crate::znp::serve(&connection, io).await,
            _ => crate::deconz::serve(&connection, io).await,
        }
    }
}
