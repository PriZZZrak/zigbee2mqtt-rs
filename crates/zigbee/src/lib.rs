//! The Zigbee core of zigbee2mqtt-rs (zigbee-herdsman's part of zigbee2mqtt): the device database,
//! interview, configure, requests, incoming frames with their converters, and executing
//! [`devices::Action`]s.
//!
//! <div class="warning">
//!
//! This crate is internal to [zigbee2mqtt-rs](https://github.com/founek2/zigbee2mqtt-rs) and
//! is published only as a part of it. Its API can have breaking changes in any release, and its
//! versions don't follow semantic versioning. Don't depend on it directly.
//!
//! </div>
//!
//! # Role in zigbee2mqtt-rs
//!
//! zigbee2mqtt-rs is built in layers, each a crate that depends only on the ones before it:
//! `protocol` → `model` → `adapter` → `devices` → `zigbee` → `app` → `api` → `transport`.
//!
//! [`Zigbee`] sits between the coordinator ([`adapter::Adapter`]) and the application (the `app`
//! crate). It owns `database.db` and the network's progress (interview, configure, permit join)
//! behind a private mutex. Other layers read through [`Zigbee::read`] (a read-only [`View`]) and
//! change things only through intent-level methods, which emit [`CoreEvent`]s.
//!
//! * [`Link`]: zigbee-herdsman's adapter queue. Every frame and every other adapter call goes
//!   through it, so frames to one device stay in order and a request keeps its place until its
//!   response.
//! * Requests to sleeping devices wait until the device checks in, as in zigbee-herdsman.
//! * [`Zigbee::execute_on`]: runs the [`devices::Action`]s of converters on a device or a group
//!   ([`Target`]), timers included.
//! * Incoming frames: matched to the request waiting for them, or converted by the device's
//!   definition into a payload for the application.
//!
//! What it needs from the application (friendly names, device options, state, the join policy)
//! comes through the [`Host`] trait, which the application implements. It knows nothing about
//! MQTT topics or zigbee2mqtt's payload shapes.

mod backup;
mod binding;
mod cluster_commands;
mod configure;
mod error;
mod events;
mod execute;
mod external;
mod green_power;
mod groups;
mod host;
mod ias;
mod incoming;
mod interview;
mod management;
mod network_scan;
mod poll_control;
mod queues;
mod raw;
mod read_request;
mod request;
mod scenes;
mod session;
#[cfg(test)]
pub(crate) mod test_support;
mod timers;
mod touchlink;

use parking_lot::{Mutex, MutexGuard};
use std::path::Path;
use std::sync::{Arc, OnceLock, Weak};

use anyhow::{Result, anyhow};
use tokio::sync::Notify;

pub use configure::ConfigureTrigger;
pub use error::{CoreError, CoreResult, KeyError};
pub use events::{Changed, CoreEvent, InterviewStatus, OtaFrame};
pub use execute::{GroupMember as TargetMember, Target};
pub use host::{ConverterContext, DeviceOptions, Host};
pub use network_scan::Scan;
pub use raw::{RawDestination, RawReply, RawZcl};
pub use request::{InterPanReply, Link, ZclReply};
pub use touchlink::TouchlinkDevice;

use host::Detached;
use queues::Queues;
use request::{PendingRequests, Requests};
use session::Session;
use timers::Timers;

use adapter::{COORDINATOR_ENDPOINT, NetworkInfo};
use devices::{Definition, Registry};
use model::database::{Change, Database, DeviceRecord, GroupMember, InterviewState};
use model::tasks::Tasks;
use model::util::FileWrite;
use protocol::pace::Pace;
use protocol::types::{DeviceType, EntityId, Ieee};

struct Inner {
    db: Database,
    session: Session,
    /// Requests waiting for sleeping devices (herdsman's `pendingRequests`).
    pending: PendingRequests,
}

/// Read-only access to the core's state, see [`Zigbee::read`].
pub struct View<'a> {
    pub db: &'a Database,
    /// End of the current permit join (epoch ms).
    pub permit_join_end: Option<i64>,
}

pub struct Zigbee {
    /// The coordinator behind the request queue (none in tests without an adapter)
    link: Option<Link>,
    network: NetworkInfo,
    /// The device definitions, swapped when the user's own change ([`external`])
    definitions: external::Definitions,
    inner: Mutex<Inner>,
    requests: Requests,
    /// Shared with the application: subscribers get both in one stream.
    /// Pending [`devices::Action::Timer`]s and polls.
    timers: Timers,
    /// The queues of [`devices::Action::Serialized`].
    queues: Queues,
    /// The application, see [`Host`].
    host: OnceLock<Weak<dyn Host>>,
    /// [`Zigbee::pace`]
    pace: OnceLock<Pace>,
    /// The core's tasks (event loop, timers, polls, configures, responses), cancelled by
    /// [`Zigbee::stop`]
    tasks: Tasks,
    /// Where `coordinator_backup.json` is written
    data_dir: std::path::PathBuf,
}

impl Zigbee {
    pub fn new(
        link: Option<Link>,
        network: NetworkInfo,
        registry: Registry,
        mut db: Database,
        data_dir: &Path,
        tasks: Tasks,
    ) -> Self {
        if !db.devices().any(|d| d.is_coordinator()) {
            db.add(DeviceRecord {
                id: db.next_id(),
                device_type: DeviceType::Coordinator,
                ieee_addr: network.ieee,
                nwk_addr: 0,
                ep_list: vec![COORDINATOR_ENDPOINT],
                interview_completed: true,
                interview_state: Some(InterviewState::Successful),
                ..Default::default()
            });
        }
        // written once at startup, like zigbee2mqtt
        db.mark_dirty();
        Self {
            link,
            network,
            definitions: external::Definitions::new(registry),
            inner: Mutex::new(Inner {
                pending: PendingRequests::load(db.devices().map(AsRef::as_ref)),
                db,
                session: Session::default(),
            }),
            requests: Requests::default(),
            timers: Timers::default(),
            queues: Queues::default(),
            host: OnceLock::new(),
            pace: OnceLock::new(),
            tasks,
            data_dir: data_dir.to_path_buf(),
        }
    }

    /// How long the program's own pauses take, the application's included (zigbee2mqtt's unless
    /// set).
    pub fn pace(&self) -> Pace {
        self.pace.get().copied().unwrap_or_default()
    }

    /// Sets [`Zigbee::pace`] (once, before anything runs).
    pub fn set_pace(&self, pace: Pace) {
        if self.pace.set(pace).is_err() {
            tracing::error!("The pace is set already");
        }
    }

    /// Attaches the application (once).
    pub fn set_host(&self, host: Weak<dyn Host>) {
        if self.host.set(host).is_err() {
            tracing::error!("The Zigbee core has a host already");
        }
    }

    /// The application; a detached one when it is gone (shutdown).
    fn host(&self) -> Arc<dyn Host> {
        self.host
            .get()
            .and_then(Weak::upgrade)
            .unwrap_or_else(|| Arc::new(Detached))
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock()
    }

    /// The coordinator, through the request queue.
    fn link(&self) -> Result<&Link> {
        (self.link.as_ref()).ok_or_else(|| anyhow!("no coordinator adapter connected"))
    }

    /// Reports `event` to the host, which only queues it: this may be called under the lock.
    fn emit(&self, event: CoreEvent) {
        self.host().emit(event);
    }

    /// Reports a snapshot to read again, like [`Self::emit`].
    fn changed(&self, changed: Changed) {
        self.host().changed(changed);
    }

    // --- persistence of database.db (scheduled by the application) -------------------------

    /// Wakes `notify` on every structural change of the database.
    pub fn notify_structural(&self, notify: Arc<Notify>) {
        self.lock().db.notify_structural(notify);
    }

    /// `database.db` when a change at least as urgent as `at_least` is pending, see
    /// [`Database::take_dirty`].
    pub fn take_dirty(&self, at_least: Change) -> Result<Vec<FileWrite>> {
        self.lock().db.take_dirty(at_least)
    }

    /// Marks `database.db` to be written again (after a failed write).
    pub fn mark_dirty(&self) {
        self.lock().db.mark_dirty();
    }

    /// The timers of a device or group waiting to fire.
    #[cfg(any(test, feature = "test-support"))]
    pub fn pending_timers(&self, id: EntityId) -> usize {
        self.timers.pending(id)
    }

    /// The most urgent change of the database not written yet.
    #[cfg(any(test, feature = "test-support"))]
    pub fn pending(&self) -> Option<Change> {
        self.lock().db.pending()
    }

    // --- read access -----------------------------------------------------------------------

    /// Runs `f` with read-only access to the database (under the lock: do not call back into
    /// the core from `f`).
    pub fn read<R>(&self, f: impl FnOnce(&View) -> R) -> R {
        let inner = self.lock();
        f(&View {
            db: &inner.db,
            permit_join_end: inner.session.permit_join_end(),
        })
    }

    /// Whether a coordinator is connected (else the core runs without one, in tests).
    pub fn has_adapter(&self) -> bool {
        self.link.is_some()
    }

    pub fn network(&self) -> &NetworkInfo {
        &self.network
    }

    /// The current device definitions (a later save or remove of an external definition
    /// replaces them; what is taken here stays as it is).
    pub fn registry(&self) -> Arc<Registry> {
        self.definitions.current()
    }

    /// A snapshot of a device's record: later changes don't reach it.
    pub fn device(&self, ieee: Ieee) -> Option<Arc<DeviceRecord>> {
        self.lock().db.by_ieee(ieee).cloned()
    }

    pub fn devices(&self) -> Vec<Arc<DeviceRecord>> {
        self.lock().db.devices().cloned().collect()
    }

    /// The name a device is shown with: "Coordinator" for the coordinator (zigbee2mqtt's
    /// coordinator entity), else its friendly name.
    pub fn display_name(&self, dev: &DeviceRecord) -> String {
        if dev.is_coordinator() {
            "Coordinator".to_string()
        } else {
            self.host().friendly_name(dev.ieee_addr)
        }
    }

    pub fn last_joined(&self) -> Option<Ieee> {
        self.lock().session.last_joined()
    }

    pub fn definition_for(&self, dev: &DeviceRecord) -> Option<Arc<Definition>> {
        if dev.is_coordinator() || !dev.has_definition() {
            return None;
        }
        self.registry().find_or_generate(dev)
    }

    pub fn device_snapshot(&self, ieee: Ieee) -> CoreResult<Arc<DeviceRecord>> {
        self.device(ieee).ok_or(CoreError::DeviceNotFound(ieee))
    }

    /// The member endpoints of a group (none for an unknown group).
    pub fn group_members(&self, id: u16) -> Vec<GroupMember> {
        self.lock()
            .db
            .group(id)
            .map(|g| g.members.clone())
            .unwrap_or_default()
    }

    // --- changes ---------------------------------------------------------------------------

    /// Changes a device in the database, which the persistence writes as soon as `change`
    /// asks for.
    pub fn update_device<R>(
        &self,
        ieee: Ieee,
        change: Change,
        f: impl FnOnce(&mut DeviceRecord) -> R,
    ) -> Option<R> {
        self.lock().db.update(ieee, change, f)
    }

    /// Announces changed device records (bindings, reportings, ...): `bridge/devices` is
    /// published again.
    pub fn notify_devices_changed(&self) {
        self.changed(Changed::Devices);
    }

    /// Adds a database group (no-op when it exists).
    pub fn add_group(&self, id: u16) {
        self.lock().db.add_group(id);
    }

    /// Drops the database group and its pending timers.
    pub fn forget_group(&self, id: u16) {
        self.lock().db.remove_group(id);
        self.timers.clear(EntityId::Group(id));
        self.queues.clear(EntityId::Group(id));
    }

    /// Drops what the core keeps about a device that left or was removed: its database record
    /// and group memberships, interview / configure progress, requests waiting for it, pending
    /// timers and its generated definition. The application calls it after dropping its own part (state, converter
    /// store), which is the one place a device is forgotten.
    pub fn forget(&self, ieee: Ieee) {
        let in_groups = {
            let mut inner = self.lock();
            let in_groups = !inner.db.groups_of(ieee, None).is_empty();
            inner.db.remove(ieee);
            inner.session.forget(ieee);
            inner.pending.forget(ieee);
            in_groups
        };
        self.timers.clear(EntityId::Device(ieee));
        self.queues.clear(EntityId::Device(ieee));
        self.registry().forget_generated(ieee);
        if in_groups {
            self.changed(Changed::Groups);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::request::ZclRequest;
    use super::test_support::test_core;
    use devices::{Action, Payload};
    use protocol::types::{EntityId, Ieee};

    /// [`super::Zigbee::forget`] (the core's part of the application's `forget`, which also
    /// clears its state cache): the record, group memberships, the session, the requests waiting
    /// for the device and timers go.
    #[tokio::test(start_paused = true)]
    async fn forget_leaves_nothing_behind() {
        let ieee = Ieee(0x0015_8d00_0123_4567);
        let record = json!({
            "id": 2, "type": "EndDevice", "ieeeAddr": ieee, "nwkAddr": 4660,
            "manufName": "Shelly", "modelId": "BLU Remote Control ZB", "epList": [1],
            "endpoints": {}, "interviewCompleted": true, "meta": {}
        });
        let group = json!({
            "id": 3, "type": "Group", "groupID": 5, "meta": {},
            "members": [{"deviceIeeeAddr": ieee, "endpointID": 1}]
        });
        let (zigbee, _host) = test_core("forget", &[record, group]);
        assert!(zigbee.lock().session.start_interview(ieee));
        let timer = Action::Timer {
            key: "t".into(),
            ms: 60_000,
            action: Box::new(Action::PublishState(Payload::new())),
        };
        zigbee.execute(ieee, &timer).await.unwrap();
        assert_eq!(zigbee.timers.pending(EntityId::Device(ieee)), 1);
        let queued = Action::Serialized {
            key: "q".into(),
            actions: vec![],
        };
        zigbee.execute(ieee, &queued).await.unwrap();
        assert_eq!(zigbee.queues.len(EntityId::Device(ieee)), 1);
        // a sleeping device: the read that can't be sent (no adapter) waits for it
        zigbee.lock().pending.reset_timeout(ieee, Some(60.0));
        let read = ZclRequest::global(4660, 1, 0x0006, 0x00, vec![0, 0]);
        let request = tokio::spawn({
            let zigbee = zigbee.clone();
            async move { zigbee.zcl_exchange(read).await }
        });
        tokio::task::yield_now().await;
        assert!(zigbee.lock().pending.has_pending(ieee));

        zigbee.forget(ieee);
        assert!(zigbee.device(ieee).is_none());
        assert!(zigbee.group_members(5).is_empty());
        assert!(!zigbee.lock().session.knows(ieee));
        assert_eq!(zigbee.timers.pending(EntityId::Device(ieee)), 0);
        assert!(!zigbee.lock().pending.has_pending(ieee));
        assert_eq!(zigbee.lock().pending.timeout(ieee), 0);
        assert_eq!(zigbee.queues.len(EntityId::Device(ieee)), 0);
        assert!(
            request.await.unwrap().is_err(),
            "the caller isn't left waiting"
        );
    }
}

zigbee2mqtt_rs_derive::log_modules!();
