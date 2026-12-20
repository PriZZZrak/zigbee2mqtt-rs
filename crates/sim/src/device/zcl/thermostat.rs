//! Thermostat: moving the setpoints, and the weekly schedule.

use zigbee_primitives::wire::{Reader, Truncated, Writer};
use zigbee_zcl::attr::thermostat as attribute;
use zigbee_zcl::command::thermostat as id;
use zigbee_zcl::{response, status};

use super::Call;

/// The transitions of one day, as they are sent.
#[derive(Debug, Clone)]
pub(in crate::device) struct ScheduleDay {
    count: u8,
    transitions: Vec<u8>,
}

const HEAT: u8 = 0x01;
const COOL: u8 = 0x02;

impl Call<'_> {
    pub(super) fn thermostat(&mut self, r: &mut Reader<'_>) -> Result<u8, Truncated> {
        match self.command {
            id::SETPOINT_RAISE_LOWER => {
                let (mode, amount) = (r.u8()?, f64::from(r.i8()?));
                let setpoints: &[u16] = match mode {
                    0 => &[attribute::OCCUPIED_HEATING_SETPOINT],
                    1 => &[attribute::OCCUPIED_COOLING_SETPOINT],
                    2 => &[
                        attribute::OCCUPIED_HEATING_SETPOINT,
                        attribute::OCCUPIED_COOLING_SETPOINT,
                    ],
                    _ => return Ok(status::INVALID_FIELD),
                };
                for setpoint in setpoints {
                    if let Some(now) = self.get(self.cluster, *setpoint) {
                        // tenths of a degree, in an attribute of hundredths
                        self.set(self.cluster, *setpoint, now + amount * 10.0);
                    }
                }
            }
            id::SET_WEEKLY_SCHEDULE => {
                let (count, days, mode) = (r.u8()?, r.u8()?, r.u8()?);
                let temperatures = (mode & HEAT) + ((mode & COOL) >> 1);
                let size = usize::from(count) * (2 + 2 * usize::from(temperatures));
                let transitions = r.bytes(size)?.to_vec();
                for day in days_in(days) {
                    let transitions = transitions.clone();
                    let schedule = ScheduleDay { count, transitions };
                    self.state.schedule.insert((day, mode), schedule);
                }
            }
            id::GET_WEEKLY_SCHEDULE => {
                let (days, mode) = (r.u8()?, r.u8()?);
                for day in days_in(days) {
                    let found = self.state.schedule.get(&(day, mode));
                    let mut p = vec![found.map_or(0, |s| s.count), 1 << day, mode];
                    p.put_bytes(found.map_or(&[], |s| &s.transitions));
                    self.reply(response::thermostat::GET_WEEKLY_SCHEDULE_RESPONSE, p);
                }
            }
            id::CLEAR_WEEKLY_SCHEDULE => self.state.schedule.clear(),
            _ => return Ok(status::UNSUP_COMMAND),
        }
        Ok(status::SUCCESS)
    }
}

/// The days in a bitmap: Sunday to Saturday, and the holiday.
fn days_in(bitmap: u8) -> impl Iterator<Item = u8> {
    (0..8).filter(move |day| bitmap & (1 << day) != 0)
}
