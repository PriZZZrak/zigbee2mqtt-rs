//! `legacy.fromZigbee.moesS_thermostat` and the `legacy.toZigbee.moesS_thermostat_*`
//! converters (Moes BRT-100-TRV).

use std::sync::Arc;

use serde_json::{Value as Json, json};

use super::super::super::CLUSTER;
use super::super::first_dp_value;
use super::{done, programming, send_bool, send_enum, send_raw, send_value, tz, unsigned};
use crate::converters::fz;
use crate::number::number_json;
use crate::utils::{assert_number, assert_string};
use crate::{
    Fields, FromZigbee, Meta, Payload, PayloadExt, SetResult, ToZigbee, ZclMessage, command_types,
};
use protocol::js;
use protocol::types::OnOff;

/// The `moesS*` datapoints.
mod dp {
    pub const SYSTEM_MODE: u8 = 1;
    pub const HEATING_SETPOINT: u8 = 2;
    pub const LOCAL_TEMP: u8 = 3;
    pub const BOOST_HEATING: u8 = 4;
    pub const BOOST_HEATING_COUNTDOWN: u8 = 5;
    pub const RESET: u8 = 7;
    pub const WINDOW_DETECTION_FUNKTION_A2: u8 = 8;
    pub const WINDOW_DETECTION: u8 = 9;
    pub const CHILD_LOCK: u8 = 13;
    pub const BATTERY: u8 = 14;
    pub const SCHEDULE: u8 = 101;
    pub const BOOST_HEATING_COUNTDOWN_TIME_SET: u8 = 103;
    pub const VALVE_POSITION: u8 = 104;
    pub const COMPENSATION_TEMP_SET: u8 = 105;
    pub const ECO_MODE: u8 = 106;
    pub const ECO_MODE_TEMP_SET: u8 = 107;
    pub const MAX_TEMP_SET: u8 = 108;
    pub const MIN_TEMP_SET: u8 = 109;
}

/// The presets of datapoint 1, by value.
const PRESETS: [&str; 4] = ["programming", "manual", "temporary_manual", "holiday"];

/// `"HH:MM/T°C"` of the 12 entries of the schedule (`[hour, minute, temperature * 2]` each),
/// two spaces apart; a missing hour or minute throws in herdsman.
fn programming_mode(value: &Json) -> Option<String> {
    let at = |i: usize| value.get(i).filter(|v| !v.is_null());
    let pad = |v: &Json| format!("{:0>2}", js::string(v));
    let mut items = Vec::with_capacity(12);
    for i in 0..12 {
        let (h, m) = (at(i * 3)?, at(i * 3 + 1)?);
        let temp = at(i * 3 + 2).map_or(f64::NAN, js::number) / 2.0;
        items.push(format!(
            "{}:{}/{}°C",
            pad(h),
            pad(m),
            js::number_to_string(temp)
        ));
    }
    Some(items.join("  "))
}

/// `legacy.fromZigbee.moesS_thermostat`: the first datapoint.
fn moes_s(msg: &ZclMessage, meta: &Meta) -> Option<Payload> {
    let (dp, value) = first_dp_value(msg)?;
    let on = js::truthy(&value);
    let mut r = Payload::new();
    match dp {
        dp::SYSTEM_MODE => {
            if let Some(preset) = super::indexed(&PRESETS, &value) {
                r.set("preset", preset);
            }
            r.set("system_mode", "heat");
        }
        dp::HEATING_SETPOINT => r.set("current_heating_setpoint", value),
        dp::LOCAL_TEMP => r.set("local_temperature", number_json(js::number(&value) / 10.0)),
        dp::BOOST_HEATING => r.set("boost_heating", OnOff::from(on)),
        dp::BOOST_HEATING_COUNTDOWN => r.set("boost_heating_countdown", value),
        dp::RESET => {
            r.set("running_state", if on { "idle" } else { "heat" });
            r.set("valve_state", if on { "CLOSED" } else { "OPEN" });
        }
        dp::WINDOW_DETECTION_FUNKTION_A2 => r.set("window_detection", OnOff::from(on)),
        dp::WINDOW_DETECTION => r.set("window", if on { "CLOSED" } else { "OPEN" }),
        dp::CHILD_LOCK => r.set("child_lock", if on { "LOCK" } else { "UNLOCK" }),
        dp::BATTERY => r.set("battery", value),
        dp::BOOST_HEATING_COUNTDOWN_TIME_SET => r.set("boost_heating_countdown_time_set", value),
        dp::VALVE_POSITION => r.set("position", value),
        dp::COMPENSATION_TEMP_SET => {
            // the valve reports the recalibrated temperature only once it changes: move it by
            // the change of the calibration
            let state = meta.state;
            let known = |k: &str| state.get(k).filter(|v| !v.is_null());
            if let (Some(_), Some(_)) = (
                known("local_temperature"),
                known("local_temperature_calibration"),
            ) {
                let local = state.get_f64("local_temperature").unwrap_or(f64::NAN);
                let calibration = state
                    .get_f64("local_temperature_calibration")
                    .unwrap_or(f64::NAN);
                let temp = local + (js::number(&value) - calibration);
                r.set("local_temperature", number_json(temp));
            }
            r.set("local_temperature_calibration", value);
        }
        dp::ECO_MODE => r.set("eco_mode", OnOff::from(on)),
        dp::ECO_MODE_TEMP_SET => r.set("eco_temperature", value),
        dp::MAX_TEMP_SET => r.set("max_temperature", value),
        dp::MIN_TEMP_SET => r.set("min_temperature", value),
        dp::SCHEDULE => r.set("programming_mode", programming_mode(&value)?),
        _ => {
            tracing::debug!("Unrecognized DP #{dp} with data {value}");
            return None;
        }
    }
    Some(r)
}

/// `legacy.fromZigbee.moesS_thermostat`
pub fn fz_moes_s_thermostat() -> FromZigbee {
    let types = command_types(["dataResponse", "dataReport"]);
    fz(CLUSTER, types, vec![], Arc::new(moes_s))
}

/// `legacy.toZigbee.moesS_thermostat_system_mode`: always `heat`, nothing sent.
pub fn tz_moes_s_thermostat_system_mode() -> ToZigbee {
    ToZigbee::new(["system_mode"]).on_set(|_, _, _| {
        let mut state = Payload::new();
        state.set("system_mode", "heat");
        Ok(SetResult {
            actions: vec![],
            state,
        })
    })
}

/// `legacy.toZigbee.moesS_thermostat_preset`: an unknown preset is sent as 0.
pub fn tz_moes_s_thermostat_preset() -> ToZigbee {
    tz("preset", |v| {
        let preset = v
            .as_str()
            .and_then(|v| PRESETS.iter().position(|p| *p == v))
            .unwrap_or_default();
        send_enum(dp::SYSTEM_MODE, u8::try_from(preset)?)
    })
}

/// `legacy.toZigbee.moesS_thermostat_current_heating_setpoint`: whole degrees.
pub fn tz_moes_s_thermostat_current_heating_setpoint() -> ToZigbee {
    tz("current_heating_setpoint", |v| {
        let temp = js::math_round(assert_number(v, None)?);
        send_value(dp::HEATING_SETPOINT, &json!(temp))
    })
}

/// `legacy.toZigbee.moesS_thermostat_boost_heating`
pub fn tz_moes_s_thermostat_boost_heating() -> ToZigbee {
    tz("boost_heating", |v| {
        send_bool(dp::BOOST_HEATING, v.as_str() == Some("ON"))
    })
}

/// `legacy.toZigbee.moesS_thermostat_window_detection`
pub fn tz_moes_s_thermostat_window_detection() -> ToZigbee {
    tz("window_detection", |v| {
        send_bool(dp::WINDOW_DETECTION_FUNKTION_A2, v.as_str() == Some("ON"))
    })
}

/// `legacy.toZigbee.moesS_thermostat_child_lock`
pub fn tz_moes_s_thermostat_child_lock() -> ToZigbee {
    tz("child_lock", |v| {
        send_bool(dp::CHILD_LOCK, v.as_str() == Some("LOCK"))
    })
}

/// `legacy.toZigbee.moesS_thermostat_boostHeatingCountdownTimeSet`
pub fn tz_moes_s_thermostat_boost_heating_countdown_time_set() -> ToZigbee {
    tz("boost_heating_countdown_time_set", |v| {
        send_value(dp::BOOST_HEATING_COUNTDOWN_TIME_SET, v)
    })
}

/// `legacy.toZigbee.moesS_thermostat_temperature_calibration`: whole degrees, two's
/// complement.
pub fn tz_moes_s_thermostat_temperature_calibration() -> ToZigbee {
    tz("local_temperature_calibration", |v| {
        let temp = js::math_round(assert_number(v, None)?);
        send_value(dp::COMPENSATION_TEMP_SET, &json!(unsigned(temp)))
    })
}

/// `legacy.toZigbee.moesS_thermostat_moesSecoMode`
pub fn tz_moes_s_thermostat_eco_mode() -> ToZigbee {
    tz("eco_mode", |v| {
        send_bool(dp::ECO_MODE, v.as_str() == Some("ON"))
    })
}

/// `Math.round(value)`
fn rounded(value: &Json) -> Json {
    number_json(js::math_round(js::number(value)))
}

/// `legacy.toZigbee.moesS_thermostat_eco_temperature`
pub fn tz_moes_s_thermostat_eco_temperature() -> ToZigbee {
    tz("eco_temperature", |v| {
        send_value(dp::ECO_MODE_TEMP_SET, &rounded(v))
    })
}

/// `legacy.toZigbee.moesS_thermostat_max_temperature`
pub fn tz_moes_s_thermostat_max_temperature() -> ToZigbee {
    tz("max_temperature", |v| {
        send_value(dp::MAX_TEMP_SET, &rounded(v))
    })
}

/// `legacy.toZigbee.moesS_thermostat_min_temperature`
pub fn tz_moes_s_thermostat_min_temperature() -> ToZigbee {
    tz("min_temperature", |v| {
        send_value(dp::MIN_TEMP_SET, &rounded(v))
    })
}

/// `legacy.toZigbee.moesS_thermostat_schedule_programming`: 12 `"HH:MM/T°C"` entries two
/// spaces apart, temperatures in half degrees.
pub fn tz_moes_s_thermostat_schedule_programming() -> ToZigbee {
    ToZigbee::new(["programming_mode"]).on_set(|_, value, _| {
        let text = assert_string(value, None)?;
        done(send_raw(dp::SCHEDULE, &programming(text, "  ", 12, 2.0)?)?)
    })
}
