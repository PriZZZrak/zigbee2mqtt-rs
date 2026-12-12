//! `legacy.fromZigbee.etop_thermostat`, `legacy.toZigbee.etop_thermostat_system_mode` and
//! `etop_thermostat_away_mode` (ETOP HT-08 / HT-10, Immax 07703L).

use std::sync::Arc;

use anyhow::Result;
use serde_json::Value as Json;

use super::super::super::CLUSTER;
use super::super::first_dp_value;
use super::{actions, dp, send_bool, send_enum};
use crate::converters::fz;
use crate::{Action, FromZigbee, Payload, PayloadExt, ToZigbee, ZclMessage, command_types};
use protocol::js;
use protocol::types::OnOff;

/// The pause between switching on and setting the mode (herdsman `utils.sleep(500)`).
const PAUSE_MS: u64 = 500;
/// The modes of datapoint 4.
const MANUAL: u8 = 0;
const AWAY: u8 = 1;
const AUTO: u8 = 2;

/// `(value / 10).toFixed(1)`: a string.
fn tenths_text(value: &Json) -> String {
    js::to_fixed(js::number(value) / 10.0, 1)
}

/// `legacy.fromZigbee.etop_thermostat`: the first datapoint; 101..107 are the weekly schedule's.
fn etop(msg: &ZclMessage) -> Option<Payload> {
    let (dp, value) = first_dp_value(msg)?;
    let mut r = Payload::new();
    match dp {
        101..=107 => return None,
        dp::STATE => {
            if !js::truthy(&value) {
                r.set("system_mode", "off");
            }
        }
        dp::ETOP_ERROR_STATUS => {
            let bits = js::to_int32(js::number(&value));
            let bit = |n: u32| OnOff::from(bits & (1 << n) != 0);
            r.set("high_temperature", bit(0));
            r.set("low_temperature", bit(1));
            r.set("internal_sensor_error", bit(2));
            r.set("external_sensor_error", bit(3));
            r.set("battery_low", bits & (1 << 4) != 0);
            r.set("device_offline", bit(5));
        }
        dp::CHILD_LOCK => r.set(
            "child_lock",
            if js::truthy(&value) { "LOCK" } else { "UNLOCK" },
        ),
        dp::HEATING_SETPOINT => r.set("current_heating_setpoint", tenths_text(&value)),
        dp::LOCAL_TEMP => r.set("local_temperature", tenths_text(&value)),
        dp::MODE => {
            let (system_mode, away, preset) = match value.as_u64() {
                Some(0) => ("heat", OnOff::Off, "none"),
                Some(1) => ("heat", OnOff::On, "away"),
                Some(2) => ("auto", OnOff::Off, "none"),
                _ => {
                    tracing::warn!("Preset {value} is not recognized.");
                    return None;
                }
            };
            r.set("system_mode", system_mode);
            r.set("away_mode", away);
            r.set("preset", preset);
        }
        dp::RUNNING_STATE => {
            r.set(
                "running_state",
                if js::truthy(&value) { "heat" } else { "idle" },
            );
        }
        _ => {
            tracing::debug!("Unrecognized DP #{dp} with data {value}");
            return None;
        }
    }
    Some(r)
}

/// `legacy.fromZigbee.etop_thermostat`
pub fn fz_etop_thermostat() -> FromZigbee {
    let types = command_types(["dataResponse", "dataReport"]);
    fz(CLUSTER, types, vec![], Arc::new(|msg, _| etop(msg)))
}

/// Switches on, pauses, then sets the mode.
fn on_then_mode(mode: u8) -> Result<Vec<Action>> {
    Ok(vec![
        send_bool(dp::STATE, true)?,
        Action::Wait { ms: PAUSE_MS },
        send_enum(dp::MODE, mode)?,
    ])
}

/// `legacy.toZigbee.etop_thermostat_system_mode`: `off`, `heat` (manual) or `auto`; anything
/// else does nothing.
pub fn tz_etop_thermostat_system_mode() -> ToZigbee {
    ToZigbee::new(["system_mode"]).on_set(|_, value, _| {
        actions(match value.as_str() {
            Some("off") => vec![send_bool(dp::STATE, false)?],
            Some("heat") => on_then_mode(MANUAL)?,
            Some("auto") => on_then_mode(AUTO)?,
            _ => vec![],
        })
    })
}

/// `legacy.toZigbee.etop_thermostat_away_mode`
pub fn tz_etop_thermostat_away_mode() -> ToZigbee {
    ToZigbee::new(["away_mode"]).on_set(|_, value, _| {
        actions(match value.as_str() {
            Some("ON") => on_then_mode(AWAY)?,
            Some("OFF") => vec![send_enum(dp::MODE, MANUAL)?],
            _ => vec![],
        })
    })
}
