//! `legacy.fromZigbee.woox_thermostat` and the `legacy.toZigbee.woox_*` converters (Woox
//! R7067): temperatures in half degrees, the setpoint in tenths.

use std::sync::Arc;

use anyhow::Result;
use serde_json::{Value as Json, json};

use super::super::super::CLUSTER;
use super::super::super::datapoints::data_value;
use super::super::{dp_of, dp_values};
use super::{round_tenths, send_bool, send_enum, send_value, tz};
use crate::converters::fz;
use crate::number::number_json;
use crate::{
    Action, FromZigbee, Payload, PayloadExt, SetResult, ToZigbee, ZclMessage, command_types,
};
use protocol::js;
use protocol::types::OnOff;

/// The `woox*` datapoints.
mod dp {
    pub const MODE: u8 = 2;
    pub const FAULT_ALARM: u8 = 45;
    pub const MANUAL_TEMPERATURE_SETPOINT: u8 = 16;
    pub const LOCAL_TEMPERATURE: u8 = 24;
    pub const CHILD_LOCK: u8 = 30;
    pub const BATTERY_CAPACITY: u8 = 34;
    pub const COMFORT_TEMPERATURE: u8 = 101;
    pub const ENERGY_SAVING_TEMPERATURE: u8 = 102;
    pub const HOLIDAY_MODE_SETTINGS: u8 = 103;
    pub const TEMPERATURE_CALIBRATION: u8 = 104;
    pub const AUTOMATIC_TEMPERATURE_SETPOINT: u8 = 105;
    pub const BOOST_HEATING: u8 = 106;
    pub const WINDOW_STATUS: u8 = 107;
    pub const PROGRAMMING_MONDAY: u8 = 109;
    pub const PROGRAMMING_SUNDAY: u8 = 115;
    pub const WINDOW_TEMPERATURE: u8 = 116;
    pub const WINDOW_TIME: u8 = 117;
    pub const BOOST_HEATING_COUNTDOWN: u8 = 118;
    pub const CONTROL_TEMPERATURE: u8 = 119;
}

/// The schedules of datapoints 109..=115.
const SCHEDULES: [&str; 7] = [
    "monday_schedule",
    "tuesday_schedule",
    "wednesday_schedule",
    "thursday_schedule",
    "friday_schedule",
    "saturday_schedule",
    "sunday_schedule",
];
/// The modes of datapoint 2
const AUTO: u8 = 0;
const HEAT: u8 = 1;
const AWAY: u8 = 2;

/// `Number.parseFloat((value / 2).toFixed(1))`
fn halves(value: &Json) -> Json {
    super::divided(value, 2.0)
}

/// `value.join()` of a raw datapoint
fn joined(value: &Json) -> String {
    let items = value.as_array().map(Vec::as_slice).unwrap_or_default();
    items.iter().map(js::string).collect::<Vec<_>>().join(",")
}

/// One datapoint of `legacy.fromZigbee.woox_thermostat` into `r`.
fn datapoint(r: &mut Payload, dp: u8, value: Json) {
    let on = js::truthy(&value);
    match dp {
        dp::MODE => {
            let (system_mode, away) = match value.as_u64() {
                Some(0) => ("auto", OnOff::Off),
                Some(1) => ("heat", OnOff::Off),
                Some(2) => ("auto", OnOff::On),
                _ => ("off", OnOff::Off),
            };
            r.set("system_mode", system_mode);
            r.set("away_mode", away);
        }
        dp::MANUAL_TEMPERATURE_SETPOINT => {
            r.set("current_heating_setpoint", halves(&value));
            r.set("manual_heating_setpoint", halves(&value));
        }
        dp::AUTOMATIC_TEMPERATURE_SETPOINT => {
            r.set("current_heating_setpoint", halves(&value));
            r.set("auto_heating_setpoint", halves(&value));
        }
        dp::LOCAL_TEMPERATURE => r.set("local_temperature", super::tenths(&value)),
        dp::TEMPERATURE_CALIBRATION => {
            r.set("local_temperature_calibration", super::tenths(&value));
        }
        dp::WINDOW_STATUS => {
            let open = value.get(0).is_some_and(js::truthy);
            r.set("window_detection", if open { "OPEN" } else { "CLOSED" });
        }
        dp::WINDOW_TEMPERATURE => r.set("window_detection_temperature", halves(&value)),
        dp::WINDOW_TIME => r.set("window_detection_time", value),
        dp::CHILD_LOCK => r.set("child_lock", if on { "LOCK" } else { "UNLOCK" }),
        dp::BATTERY_CAPACITY => {
            let low = js::number(&value) < 30.0;
            r.set("battery", value);
            r.set("battery_low", u8::from(low));
        }
        dp::BOOST_HEATING_COUNTDOWN => r.set("boost_time", value),
        dp::ENERGY_SAVING_TEMPERATURE => r.set("eco_temperature", halves(&value)),
        dp::COMFORT_TEMPERATURE => r.set("comfort_temperature", halves(&value)),
        dp::BOOST_HEATING => r.set("boost_heating", OnOff::from(on)),
        dp::FAULT_ALARM => r.set("error_status", value),
        dp::PROGRAMMING_MONDAY..=dp::PROGRAMMING_SUNDAY => {
            let day = SCHEDULES[usize::from(dp - dp::PROGRAMMING_MONDAY)];
            r.set(day, joined(&value));
        }
        dp::HOLIDAY_MODE_SETTINGS => r.set("holidays_schedule", joined(&value)),
        _ => {}
    }
}

/// `legacy.fromZigbee.woox_thermostat`: every datapoint of the message.
fn woox(msg: &ZclMessage) -> Payload {
    let mut r = Payload::new();
    for dp_value in dp_values(msg) {
        let Some(dp) = dp_of(dp_value) else { continue };
        datapoint(&mut r, dp, data_value(dp_value));
        tracing::debug!("Unrecognized DP #{dp} with data {}", dp_value["data"]);
    }
    r
}

/// `legacy.fromZigbee.woox_thermostat`
pub fn fz_woox_thermostat() -> FromZigbee {
    let types = command_types(["dataResponse", "dataReport"]);
    fz(CLUSTER, types, vec![], Arc::new(|msg, _| Some(woox(msg))))
}

/// Sends `actions` and keeps `current_heating_setpoint` in the state.
fn with_setpoint(actions: Vec<Action>, setpoint: u8) -> Result<SetResult> {
    let mut state = Payload::new();
    state.set("current_heating_setpoint", setpoint);
    Ok(SetResult { actions, state })
}

/// The auto mode at 22 °C
fn auto() -> Result<SetResult> {
    with_setpoint(
        vec![
            send_enum(dp::MODE, AUTO)?,
            send_value(dp::CONTROL_TEMPERATURE, &json!(220))?,
        ],
        22,
    )
}

/// `legacy.toZigbee.woox_thermostat_child_lock`
pub fn tz_woox_thermostat_child_lock() -> ToZigbee {
    tz("child_lock", |v| {
        send_bool(dp::CHILD_LOCK, v.as_str() == Some("LOCK"))
    })
}

/// `legacy.toZigbee.woox_thermostat_current_heating_setpoint`
pub fn tz_woox_thermostat_current_heating_setpoint() -> ToZigbee {
    tz("current_heating_setpoint", |v| {
        send_value(dp::CONTROL_TEMPERATURE, &round_tenths(v))
    })
}

/// `legacy.toZigbee.woox_thermostat_system_mode`: `auto` at 22 °C, `heat` at 17 °C.
pub fn tz_woox_thermostat_system_mode() -> ToZigbee {
    ToZigbee::new(["system_mode"]).on_set(|_, value, _| match value.as_str() {
        Some("auto") => auto(),
        Some("heat") => with_setpoint(
            vec![
                send_enum(dp::MODE, HEAT)?,
                send_value(dp::CONTROL_TEMPERATURE, &json!(170))?,
            ],
            17,
        ),
        _ => {
            tracing::debug!("Woox thermostat: uknown mode {value}");
            Ok(SetResult::default())
        }
    })
}

/// `legacy.toZigbee.woox_away_mode`: `OFF` is the auto mode at 22 °C.
pub fn tz_woox_away_mode() -> ToZigbee {
    ToZigbee::new(["away_mode"]).on_set(|_, value, _| {
        if value.as_str() == Some("ON") {
            with_setpoint(vec![send_enum(dp::MODE, AWAY)?], 0)
        } else {
            auto()
        }
    })
}

/// `Math.round(value * 2)`
fn doubled(value: &Json) -> Json {
    number_json(js::math_round(js::number(value) * 2.0))
}

/// `legacy.toZigbee.woox_comfort_temperature`
pub fn tz_woox_comfort_temperature() -> ToZigbee {
    tz("comfort_temperature", |v| {
        send_value(dp::COMFORT_TEMPERATURE, &doubled(v))
    })
}

/// `legacy.toZigbee.woox_eco_temperature`
pub fn tz_woox_eco_temperature() -> ToZigbee {
    tz("eco_temperature", |v| {
        send_value(dp::ENERGY_SAVING_TEMPERATURE, &doubled(v))
    })
}

/// `legacy.toZigbee.woox_window_detection_temperature`
pub fn tz_woox_window_detection_temperature() -> ToZigbee {
    tz("window_detection_temperature", |v| {
        send_value(dp::WINDOW_TEMPERATURE, &doubled(v))
    })
}

/// `legacy.toZigbee.woox_local_temperature_calibration`: tenths, a negative one from 4096.
pub fn tz_woox_local_temperature_calibration() -> ToZigbee {
    tz("local_temperature_calibration", |v| {
        let n = js::number(v);
        let n = if n < 0.0 { n + 4096.0 } else { n };
        send_value(dp::TEMPERATURE_CALIBRATION, &round_tenths(&json!(n)))
    })
}

/// `legacy.toZigbee.woox_window_detection_time`
pub fn tz_woox_window_detection_time() -> ToZigbee {
    tz("window_detection_time", |v| send_value(dp::WINDOW_TIME, v))
}

/// `legacy.toZigbee.woox_boost_heating`
pub fn tz_woox_boost_heating() -> ToZigbee {
    tz("boost_heating", |v| {
        send_bool(dp::BOOST_HEATING, v.as_str() == Some("ON"))
    })
}

/// `legacy.toZigbee.woox_<day>_schedule` / `woox_holidays_schedule` (`key`): only logs a
/// warning, nothing is sent.
pub fn tz_woox_schedule(key: &str) -> ToZigbee {
    ToZigbee::new([key]).on_set(|key, _, _| {
        tracing::warn!("{key}");
        Ok(SetResult::default())
    })
}
