//! Window Covering: 0 % is open, 100 % closed.

use zigbee_primitives::wire::{Reader, Truncated};
use zigbee_zcl::attr::window_covering as attribute;
use zigbee_zcl::command::window_covering as id;
use zigbee_zcl::status;

use super::Call;

const OPEN: f64 = 0.0;
const CLOSED: f64 = 100.0;

impl Call<'_> {
    pub(super) fn cover(&mut self, r: &mut Reader<'_>) -> Result<u8, Truncated> {
        let lift = attribute::CURRENT_POSITION_LIFT_PERCENTAGE;
        let tilt = attribute::CURRENT_POSITION_TILT_PERCENTAGE;
        let (attribute, to) = match self.command {
            id::UP_OPEN => (lift, OPEN),
            id::DOWN_CLOSE => (lift, CLOSED),
            id::STOP => {
                self.stop();
                return Ok(status::SUCCESS);
            }
            id::GO_TO_LIFT_PERCENTAGE => (lift, f64::from(r.u8()?)),
            id::GO_TO_TILT_PERCENTAGE => (tilt, f64::from(r.u8()?)),
            _ => return Ok(status::UNSUP_COMMAND),
        };
        if to > CLOSED {
            return Ok(status::INVALID_VALUE);
        }
        self.travel(attribute, to);
        Ok(status::SUCCESS)
    }

    /// Travel to a position, at the cover's speed.
    pub(super) fn travel(&mut self, attribute: u16, to: f64) {
        let cluster = zigbee_zcl::cluster_id::WINDOW_COVERING;
        let now = self.get(cluster, attribute).unwrap_or(to);
        let share = (to - now).abs() / CLOSED;
        let duration = self.device.travel_time.mul_f64(share);
        self.go_in(cluster, attribute, to, duration, false);
    }
}
