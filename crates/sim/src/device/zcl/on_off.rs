//! On/Off.

use zigbee_primitives::wire::{Reader, Truncated};
use zigbee_zcl::command::on_off as id;
use zigbee_zcl::{Value, attr, cluster_id, status};

use super::{Call, tenths};
use crate::device::{Context, DeviceState, Reaction, SimDevice, Task};

/// The lowest level of a lamp that is on.
const MIN_LEVEL: f64 = 1.0;
const FULL: f64 = 254.0;

impl Call<'_> {
    pub(super) fn on_off(&mut self, r: &mut Reader<'_>) -> Result<u8, Truncated> {
        match self.command {
            id::OFF | id::OFF_WITH_EFFECT => self.switch(false),
            id::ON | id::ON_WITH_RECALL_GLOBAL_SCENE => self.switch(true),
            id::TOGGLE => self.switch(!self.is_on()),
            id::ON_WITH_TIMED_OFF => {
                const ONLY_WHEN_ON: u8 = 0x01;
                let control = r.u8()?;
                let on_time = tenths(r.u16()?);
                let _off_wait = r.u16()?;
                if control & ONLY_WHEN_ON != 0 && !self.is_on() {
                    return Ok(status::SUCCESS);
                }
                self.switch(true);
                if !on_time.is_zero() {
                    let at = self.cx.now + on_time;
                    self.state.off_at.insert(self.endpoint, at);
                    let task = Task::SwitchOff(self.endpoint);
                    self.reaction.tasks.push((on_time, task));
                }
            }
            _ => return Ok(status::UNSUP_COMMAND),
        }
        Ok(status::SUCCESS)
    }

    /// Switch the endpoint. A lamp that was dimmed off comes back at the brightness it had.
    pub(super) fn switch(&mut self, on: bool) {
        self.state.off_at.remove(&self.endpoint);
        self.set(
            cluster_id::ON_OFF,
            attr::on_off::ON_OFF,
            f64::from(u8::from(on)),
        );
        let level = self.get(
            cluster_id::LEVEL_CONTROL,
            attr::level_control::CURRENT_LEVEL,
        );
        if on && level.is_some_and(|l| l <= MIN_LEVEL) {
            let last = self.state.last_level.remove(&self.endpoint);
            self.set(
                cluster_id::LEVEL_CONTROL,
                attr::level_control::CURRENT_LEVEL,
                last.unwrap_or(FULL),
            );
        }
    }
}

impl SimDevice {
    /// The on time of an on with timed off is over, unless something else came in between.
    pub(in crate::device) fn switch_off(
        &mut self,
        state: &mut DeviceState,
        cx: &Context,
        endpoint: u8,
    ) -> Reaction {
        if state.off_at.get(&endpoint).is_none_or(|at| cx.now < *at) {
            return Reaction::default();
        }
        state.off_at.remove(&endpoint);
        let key = (endpoint, cluster_id::ON_OFF, attr::on_off::ON_OFF);
        self.change(state, cx, key, Value::bool(false))
    }
}
