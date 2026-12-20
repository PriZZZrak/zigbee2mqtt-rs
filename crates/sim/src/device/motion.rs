//! Attributes that change over time: a lamp that dims, a cover that travels. The value is worked
//! out when somebody looks at it.

use std::time::Duration;

use tokio::time::Instant;
use zigbee_zcl::{Value, attr, cluster_id};

use super::report::ReportingKey;
use super::values::{number, set_number};
use super::{Context, DeviceState, Reaction, SimDevice, Task};

#[derive(Debug, Clone, Copy)]
pub(super) struct Motion {
    from: f64,
    to: f64,
    start: Instant,
    duration: Duration,
    /// Switch the endpoint off when it ends.
    switch_off: bool,
}

impl Motion {
    fn is_over(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.start) >= self.duration
    }

    fn at(&self, now: Instant) -> f64 {
        if self.is_over(now) {
            return self.to;
        }
        let passed = now.saturating_duration_since(self.start).as_secs_f64();
        self.from + (self.to - self.from) * passed / self.duration.as_secs_f64()
    }
}

impl SimDevice {
    /// Write the present value of everything that moves to its attribute.
    pub(crate) fn settle(&mut self, state: &DeviceState, now: Instant) {
        for ((endpoint, cluster, attribute), motion) in &state.motions {
            let ep = self.endpoint_mut(*endpoint);
            if let Some(attributes) = ep.and_then(|e| e.servers.get_mut(cluster)) {
                set_number(attributes, *attribute, motion.at(now));
            }
        }
    }

    /// Move an attribute to `to` over `duration`; it is reported when it gets there.
    pub(super) fn move_to(
        &mut self,
        (state, cx): (&mut DeviceState, &Context),
        key: ReportingKey,
        to: f64,
        duration: Duration,
        switch_off: bool,
    ) -> Reaction {
        let attributes = (self.endpoint(key.0)).and_then(|e| e.servers.get(&key.1));
        let Some(from) = attributes.and_then(|a| number(a, key.2)) else {
            return Reaction::default();
        };
        let motion = Motion {
            from,
            to,
            start: cx.now,
            duration,
            switch_off,
        };
        state.motions.insert(key, motion);
        if duration.is_zero() {
            return self.end_motion(state, cx, key);
        }
        Reaction {
            tasks: vec![(duration, Task::Settle(key))],
            ..Reaction::default()
        }
    }

    /// A transition reached its end, unless another one replaced it.
    pub(super) fn end_motion(
        &mut self,
        state: &mut DeviceState,
        cx: &Context,
        key: ReportingKey,
    ) -> Reaction {
        self.settle(state, cx.now);
        let Some(motion) = state.motions.get(&key).filter(|m| m.is_over(cx.now)) else {
            return Reaction::default();
        };
        let switch_off = motion.switch_off;
        state.motions.remove(&key);
        let mut reaction = self.report(state, cx, key);
        if switch_off {
            let on_off = (key.0, cluster_id::ON_OFF, attr::on_off::ON_OFF);
            reaction.merge(self.change(state, cx, on_off, Value::bool(false)));
        }
        reaction
    }

    /// Everything of `cluster` stops where it is.
    pub(super) fn stop(
        &mut self,
        state: &mut DeviceState,
        cx: &Context,
        endpoint: u8,
        cluster: u16,
    ) -> Reaction {
        self.settle(state, cx.now);
        let moving = state.motions.keys();
        let moving: Vec<ReportingKey> = moving
            .filter(|(e, c, _)| *e == endpoint && *c == cluster)
            .copied()
            .collect();
        let mut reaction = Reaction::default();
        for key in moving {
            state.motions.remove(&key);
            reaction.merge(self.report(state, cx, key));
        }
        reaction
    }
}

impl Reaction {
    pub(super) fn merge(&mut self, other: Reaction) {
        self.replies.extend(other.replies);
        self.sends.extend(other.sends);
        self.tasks.extend(other.tasks);
        self.listen = other.listen.or(self.listen);
        self.leave = other.leave.or(self.leave);
    }
}
