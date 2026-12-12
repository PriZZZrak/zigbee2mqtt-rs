//! `legacy.fromZigbee.saswell_thermostat` and the `legacy.toZigbee.saswell_thermostat_*`
//! converters (Saswell SEA801-Zigbee / SEA802-Zigbee).

use std::sync::Arc;

use serde_json::{Value as Json, json};

use super::super::super::CLUSTER;
use super::super::first_dp_value;
use super::{actions, round_tenths, send_bool, send_value, tz, unsigned};
use crate::converters::fz;
use crate::number::number_json;
use crate::{Action, FromZigbee, Payload, PayloadExt, ToZigbee, ZclMessage, command_types};
use protocol::js;
use protocol::types::OnOff;

/// The `saswell*` datapoints.
mod dp {
    pub const HEATING: u8 = 3;
    pub const WINDOW_DETECTION: u8 = 8;
    pub const FROST_DETECTION: u8 = 10;
    pub const TEMP_CALIBRATION: u8 = 27;
    pub const CHILD_LOCK: u8 = 40;
    pub const STATE: u8 = 101;
    pub const LOCAL_TEMP: u8 = 102;
    pub const HEATING_SETPOINT: u8 = 103;
    pub const BATTERY_LOW: u8 = 105;
    pub const AWAY_MODE: u8 = 106;
    pub const SCHEDULE_MODE: u8 = 107;
    pub const SCHEDULE_ENABLE: u8 = 108;
    pub const ANTI_SCALING: u8 = 130;
}

/// `thermostatScheduleMode`
fn schedule_mode(value: &Json) -> Option<&'static str> {
    Some(match value.as_u64()? {
        1 => "single",
        2 => "weekday/weekend",
        3 => "weekday/sat/sun",
        4 => "7day",
        _ => return None,
    })
}

/// Older Saswell TRVs need a pause between the state and the schedule (herdsman
/// `utils.sleep(3000)`).
const PAUSE_MS: u64 = 3000;

/// `legacy.fromZigbee.saswell_thermostat`: the first datapoint; the valve position, the
/// histories and the schedules (`tuya_thermostat_weekly_schedule_2`) publish nothing.
fn saswell(msg: &ZclMessage) -> Option<Payload> {
    let (dp, value) = first_dp_value(msg)?;
    let on = js::truthy(&value);
    let mut r = Payload::new();
    match dp {
        dp::HEATING => {
            r.set("heating", OnOff::from(on));
            r.set("running_state", if on { "heat" } else { "idle" });
        }
        dp::WINDOW_DETECTION => r.set("window_detection", OnOff::from(on)),
        dp::FROST_DETECTION => r.set("frost_detection", OnOff::from(on)),
        dp::TEMP_CALIBRATION => {
            let n = js::number(&value);
            let n = if n > 6.0 { f64::from(u32::MAX) - n } else { n };
            r.set("local_temperature_calibration", number_json(n));
        }
        dp::CHILD_LOCK => r.set("child_lock", if on { "LOCK" } else { "UNLOCK" }),
        dp::STATE => r.set("system_mode", if on { "heat" } else { "off" }),
        dp::LOCAL_TEMP => r.set("local_temperature", super::tenths(&value)),
        dp::HEATING_SETPOINT => r.set("current_heating_setpoint", super::tenths(&value)),
        dp::BATTERY_LOW => r.set("battery_low", on),
        dp::AWAY_MODE => {
            r.set("away_mode", OnOff::from(on));
            r.set("preset_mode", if on { "away" } else { "none" });
        }
        dp::SCHEDULE_MODE => {
            let Some(mode) = schedule_mode(&value) else {
                tracing::warn!("Unknown schedule mode {value}");
                return None;
            };
            r.set("schedule_mode", mode);
        }
        dp::SCHEDULE_ENABLE if on => r.set("system_mode", "auto"),
        dp::SCHEDULE_ENABLE | 104 | 109..=129 => return None,
        _ => {
            tracing::debug!("Unrecognized DP #{dp} with data {value}");
            return None;
        }
    }
    Some(r)
}

/// `legacy.fromZigbee.saswell_thermostat`
pub fn fz_saswell_thermostat() -> FromZigbee {
    let types = command_types(["dataResponse", "dataReport"]);
    fz(CLUSTER, types, vec![], Arc::new(|msg, _| saswell(msg)))
}

/// `legacy.toZigbee.saswell_thermostat_current_heating_setpoint`
pub fn tz_saswell_thermostat_current_heating_setpoint() -> ToZigbee {
    tz("current_heating_setpoint", |v| {
        send_value(dp::HEATING_SETPOINT, &round_tenths(v))
    })
}

/// `legacy.toZigbee.saswell_thermostat_mode`: on unless `off`, then the schedule for `auto`.
pub fn tz_saswell_thermostat_mode() -> ToZigbee {
    ToZigbee::new(["system_mode"]).on_set(|_, value, _| {
        let mode = value.as_str();
        actions(vec![
            send_bool(dp::STATE, mode != Some("off"))?,
            Action::Wait { ms: PAUSE_MS },
            send_bool(dp::SCHEDULE_ENABLE, mode == Some("auto"))?,
        ])
    })
}

/// `legacy.toZigbee.saswell_thermostat_away`
pub fn tz_saswell_thermostat_away() -> ToZigbee {
    tz("away_mode", |v| {
        send_bool(dp::AWAY_MODE, v.as_str() == Some("ON"))
    })
}

/// `legacy.toZigbee.saswell_thermostat_child_lock`
pub fn tz_saswell_thermostat_child_lock() -> ToZigbee {
    tz("child_lock", |v| {
        send_bool(dp::CHILD_LOCK, v.as_str() == Some("LOCK"))
    })
}

/// `legacy.toZigbee.saswell_thermostat_window_detection`
pub fn tz_saswell_thermostat_window_detection() -> ToZigbee {
    tz("window_detection", |v| {
        send_bool(dp::WINDOW_DETECTION, v.as_str() == Some("ON"))
    })
}

/// `legacy.toZigbee.saswell_thermostat_frost_detection`
pub fn tz_saswell_thermostat_frost_detection() -> ToZigbee {
    tz("frost_detection", |v| {
        send_bool(dp::FROST_DETECTION, v.as_str() == Some("ON"))
    })
}

/// `legacy.toZigbee.saswell_thermostat_anti_scaling`
pub fn tz_saswell_thermostat_anti_scaling() -> ToZigbee {
    tz("anti_scaling", |v| {
        send_bool(dp::ANTI_SCALING, v.as_str() == Some("ON"))
    })
}

/// `legacy.toZigbee.saswell_thermostat_calibration`: whole degrees, two's complement.
pub fn tz_saswell_thermostat_calibration() -> ToZigbee {
    tz("local_temperature_calibration", |v| {
        send_value(dp::TEMP_CALIBRATION, &json!(unsigned(js::number(v))))
    })
}
