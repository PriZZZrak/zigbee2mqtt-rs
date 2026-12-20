//! Level Control.

use std::time::Duration;

use zigbee_primitives::wire::{Reader, Truncated};
use zigbee_zcl::attr::level_control as attribute;
use zigbee_zcl::command::level_control as id;
use zigbee_zcl::{attr, cluster_id, status};

use super::{Call, at_rate, tenths};

/// The rate of a move that names none, in levels per second.
const DEFAULT_RATE: f64 = 50.0;

impl Call<'_> {
    pub(super) fn level(&mut self, r: &mut Reader<'_>) -> Result<u8, Truncated> {
        let with_on_off = self.command >= id::MOVE_TO_LEVEL_WITH_ON_OFF;
        let now = self.get(self.cluster, attribute::CURRENT_LEVEL);
        let now = now.unwrap_or(0.0);
        let (to, duration) = match self.command {
            id::MOVE_TO_LEVEL | id::MOVE_TO_LEVEL_WITH_ON_OFF => {
                (f64::from(r.u8()?), tenths(r.u16()?))
            }
            id::MOVE | id::MOVE_WITH_ON_OFF => {
                let to = if r.u8()? == 0 { 254.0 } else { 0.0 };
                let rate = match r.u8()? {
                    0xFF => DEFAULT_RATE,
                    rate => f64::from(rate),
                };
                (to, at_rate(to - now, rate))
            }
            id::STEP | id::STEP_WITH_ON_OFF => {
                let up = r.u8()? == 0;
                let size = f64::from(r.u8()?);
                let to = if up { now + size } else { now - size };
                (to, tenths(r.u16()?))
            }
            id::STOP | id::STOP_WITH_ON_OFF => {
                self.stop();
                return Ok(status::SUCCESS);
            }
            _ => return Ok(status::UNSUP_COMMAND),
        };
        if !with_on_off && self.ignored_while_off(attribute::OPTIONS, r) {
            return Ok(status::SUCCESS);
        }
        self.dim(to, duration, with_on_off);
        Ok(status::SUCCESS)
    }

    /// Dim to a level. `with_on_off`: the lamp goes on with it, and off at the lowest level.
    fn dim(&mut self, to: f64, duration: Duration, with_on_off: bool) {
        let limit = |id, default| self.get(self.cluster, id).unwrap_or(default);
        let (min, max) = (
            limit(attribute::MIN_LEVEL, 1.0).max(1.0),
            limit(attribute::MAX_LEVEL, 254.0),
        );
        let to = to.clamp(min, max.max(min));
        let off = with_on_off && to <= min;
        if off {
            let now = self.get(self.cluster, attribute::CURRENT_LEVEL);
            if let Some(level) = now.filter(|l| *l > min) {
                self.state.last_level.insert(self.endpoint, level);
            }
        } else if with_on_off && !self.is_on() {
            // it dims up from the lowest level
            self.state.off_at.remove(&self.endpoint);
            self.set(cluster_id::ON_OFF, attr::on_off::ON_OFF, 1.0);
        }
        let cluster = self.cluster;
        self.go_in(cluster, attribute::CURRENT_LEVEL, to, duration, off);
    }
}
