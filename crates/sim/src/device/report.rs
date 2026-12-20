//! Attribute reports, and the bindings they and a device's commands go to.

use std::time::Duration;

use tokio::time::Instant;
use zigbee_zcl::foundation::{Global, ReportingConfig};
use zigbee_zcl::{Direction, Frame, Value};
use zigbee_zdo::BindTarget;

use super::{Context, DeviceState, Outgoing, Reaction, SimDevice, Target, Task};
use crate::ncp::ReportTiming;

/// An attribute: (endpoint, cluster, attribute).
pub(crate) type ReportingKey = (u8, u16, u16);

/// No periodic reports.
const NEVER: u16 = 0xFFFF;
/// A group frame goes to every endpoint that is a member.
const ALL_ENDPOINTS: u8 = 0xFF;

/// How an attribute is reported, and what was reported last.
#[derive(Debug, Clone)]
pub(crate) struct Reporting {
    pub config: ReportingConfig,
    last: Option<Value>,
    last_at: Instant,
}

impl Reporting {
    pub fn new(config: ReportingConfig, value: Option<Value>, now: Instant) -> Self {
        Reporting {
            config,
            last: value,
            last_at: now,
        }
    }

    fn min(&self) -> Duration {
        Duration::from_secs(u64::from(self.config.min_interval))
    }

    /// Between two reports at most; `None`: only changes are reported.
    pub fn max(&self) -> Option<Duration> {
        let seconds = self.config.max_interval;
        (seconds != 0 && seconds != NEVER).then(|| Duration::from_secs(u64::from(seconds)))
    }

    /// The value moved by the reportable change; any change, for a type without one.
    fn differs(&self, value: &Value) -> bool {
        let Some(last) = &self.last else { return true };
        let change = (self.config.reportable_change.as_ref()).and_then(Value::as_f64);
        match (last.as_f64(), value.as_f64(), change) {
            (Some(a), Some(b), Some(change)) if change > 0.0 => (a - b).abs() >= change,
            _ => last != value,
        }
    }
}

impl SimDevice {
    /// Set an attribute and report it.
    pub(super) fn change(
        &mut self,
        state: &mut DeviceState,
        cx: &Context,
        key: ReportingKey,
        value: Value,
    ) -> Reaction {
        let ep = self.endpoint_mut(key.0);
        if let Some(attributes) = ep.and_then(|e| e.servers.get_mut(&key.1)) {
            attributes.insert(key.2, value);
        }
        self.report(state, cx, key)
    }

    /// Set an attribute from outside (a sensor measures something).
    pub(crate) fn set_attribute(
        &mut self,
        state: &mut DeviceState,
        cx: &Context,
        key: ReportingKey,
        value: Value,
    ) -> Reaction {
        state.motions.remove(&key);
        self.change(state, cx, key, value)
    }

    fn value(&self, (endpoint, cluster, attribute): ReportingKey) -> Option<&Value> {
        self.endpoint(endpoint)?
            .servers
            .get(&cluster)?
            .get(&attribute)
    }

    /// An attribute changed: report it when it is configured for that, at once or when its
    /// minimum interval allows it.
    pub(super) fn report(
        &self,
        state: &mut DeviceState,
        cx: &Context,
        key: ReportingKey,
    ) -> Reaction {
        match cx.timing {
            ReportTiming::EveryChange if state.reporting.contains_key(&key) => {
                self.send_report(state, cx, key)
            }
            ReportTiming::EveryChange => Reaction::default(),
            ReportTiming::AsConfigured => self.report_if_due(state, cx, key),
        }
    }

    /// Report an attribute when its configuration asks for a report now; else look again later.
    pub(super) fn report_if_due(
        &self,
        state: &mut DeviceState,
        cx: &Context,
        key: ReportingKey,
    ) -> Reaction {
        let (Some(r), Some(value)) = (state.reporting.get(&key), self.value(key)) else {
            return Reaction::default();
        };
        let passed = cx.now.saturating_duration_since(r.last_at);
        let differs = r.differs(value);
        if (differs && passed >= r.min()) || r.max().is_some_and(|max| passed >= max) {
            return self.send_report(state, cx, key);
        }
        let wait = differs.then(|| r.min().saturating_sub(passed));
        Reaction {
            tasks: wait.map(|d| (d, Task::Report(key))).into_iter().collect(),
            ..Reaction::default()
        }
    }

    /// Report an attribute to its bindings, whatever its configuration says.
    pub(crate) fn send_report(
        &self,
        state: &mut DeviceState,
        cx: &Context,
        key: ReportingKey,
    ) -> Reaction {
        let (endpoint, cluster, attribute) = key;
        let Some(value) = self.value(key).cloned() else {
            return Reaction::default();
        };
        let mut tasks = Vec::new();
        if let Some(r) = state.reporting.get_mut(&key) {
            r.last = Some(value.clone());
            r.last_at = cx.now;
            if cx.timing == ReportTiming::AsConfigured {
                tasks.extend(r.max().map(|max| (max, Task::Report(key))));
            }
        }
        let report = Global::ReportAttributes(vec![(attribute, value)]);
        let mut frame = Frame::global(
            Direction::ServerToClient,
            state.next_seq(),
            report.command_id(),
            report.encode(),
        );
        frame.header.disable_default_response = true;
        let codes = self.endpoint(endpoint).map(|e| &e.manufacturer_codes);
        frame.header.manufacturer = codes.and_then(|c| c.get(&(cluster, attribute)).copied());
        Reaction {
            sends: self.to_bindings(state, cx, (endpoint, cluster), &frame),
            tasks,
            ..Reaction::default()
        }
    }

    /// `frame` to each thing bound to the cluster.
    pub(super) fn to_bindings(
        &self,
        state: &DeviceState,
        cx: &Context,
        (endpoint, cluster): (u8, u16),
        frame: &Frame,
    ) -> Vec<(Target, Outgoing)> {
        let bound = state.bindings.iter();
        let bound = bound.filter(|b| b.source_endpoint == endpoint && b.cluster == cluster);
        let payload = frame.encode();
        bound
            .map(|b| {
                let (target, destination_endpoint) = match b.target {
                    BindTarget::Endpoint { ieee, endpoint } if ieee == cx.coordinator => {
                        (Target::Coordinator, endpoint)
                    }
                    BindTarget::Endpoint { ieee, endpoint } => (Target::Device(ieee), endpoint),
                    BindTarget::Group(group) => (Target::Group(group), ALL_ENDPOINTS),
                };
                let out = Outgoing {
                    profile: self.profile_of(endpoint),
                    cluster,
                    source_endpoint: endpoint,
                    destination_endpoint,
                    payload: payload.clone(),
                };
                (target, out)
            })
            .collect()
    }
}
