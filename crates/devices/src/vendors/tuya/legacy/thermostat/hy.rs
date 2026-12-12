//! `legacy.fromZigbee.hy_thermostat` and `legacy.toZigbee.hy_thermostat` (HY08WE).

use std::sync::Arc;

use anyhow::{Result, bail};
use serde_json::{Value as Json, json};

use super::super::super::CLUSTER;
use super::super::first_dp_value;
use super::{
    WEEK_FORMATS, actions, indexed, round_tenths, send_bool, send_enum, send_value, unsigned,
    week_key,
};
use crate::converters::fz;
use crate::{Action, FromZigbee, Payload, PayloadExt, ToZigbee, ZclMessage, command_types};
use protocol::js;
use protocol::types::OnOff;

/// The `hy*` datapoints.
mod dp {
    pub const HEATING: u8 = 102;
    pub const EXTERNAL_TEMP: u8 = 103;
    pub const AWAY_DAYS: u8 = 104;
    pub const AWAY_TEMP: u8 = 105;
    pub const MAX_TEMP_PROTECTION: u8 = 106;
    pub const MIN_TEMP_PROTECTION: u8 = 107;
    pub const TEMP_CALIBRATION: u8 = 109;
    pub const HYSTERESIS: u8 = 110;
    pub const PROTECTION_HYSTERESIS: u8 = 111;
    pub const PROTECTION_MAX_TEMP: u8 = 112;
    pub const PROTECTION_MIN_TEMP: u8 = 113;
    pub const MAX_TEMP: u8 = 114;
    pub const MIN_TEMP: u8 = 115;
    pub const SENSOR: u8 = 116;
    pub const POWER_ON_BEHAVIOR: u8 = 117;
    pub const WEEK_FORMAT: u8 = 118;
    pub const WORKDAY_SCHEDULE_1: u8 = 119;
    pub const WORKDAY_SCHEDULE_2: u8 = 120;
    pub const HOLIDAY_SCHEDULE_1: u8 = 121;
    pub const HOLIDAY_SCHEDULE_2: u8 = 122;
    pub const STATE: u8 = 125;
    pub const HEATING_SETPOINT: u8 = 126;
    pub const LOCAL_TEMP: u8 = 127;
    pub const MODE: u8 = 128;
    pub const CHILD_LOCK: u8 = 129;
    pub const ALARM: u8 = 130;
}

const SENSORS: [&str; 3] = ["internal", "external", "both"];
const POWER_ON_BEHAVIORS: [&str; 3] = ["restore", "off", "on"];
const MODES: [&str; 3] = ["manual", "auto", "away"];

/// `(value / 10).toFixed(1)`: a string.
fn tenths_text(value: &Json) -> String {
    js::to_fixed(js::number(value) / 10.0, 1)
}

/// The 3 `{hour, minute, temperature}` entries of a half day (`undefined` fields left out).
fn half_day(value: &Json) -> Json {
    let items = (0..3)
        .map(|i| {
            let mut item = Payload::new();
            for (j, key) in ["hour", "minute", "temperature"].into_iter().enumerate() {
                if let Some(v) = value.get(i * 3 + j) {
                    item.set(key, v.clone());
                }
            }
            Json::Object(item)
        })
        .collect();
    Json::Array(items)
}

/// `legacy.fromZigbee.hy_thermostat`: the first datapoint.
fn hy(msg: &ZclMessage) -> Option<Payload> {
    let (dp, value) = first_dp_value(msg)?;
    let on = js::truthy(&value);
    let mut r = Payload::new();
    match dp {
        dp::WORKDAY_SCHEDULE_1..=dp::HOLIDAY_SCHEDULE_2 => {
            let days = if dp <= dp::WORKDAY_SCHEDULE_2 {
                "workdays"
            } else {
                "holidays"
            };
            let first = matches!(dp, dp::WORKDAY_SCHEDULE_1 | dp::HOLIDAY_SCHEDULE_1);
            r.set(days, half_day(&value));
            r.set("range", if first { "am" } else { "pm" });
        }
        dp::HEATING => r.set("heating", OnOff::from(on)),
        dp::MAX_TEMP_PROTECTION => r.set("max_temperature_protection", OnOff::from(on)),
        dp::MIN_TEMP_PROTECTION => r.set("min_temperature_protection", OnOff::from(on)),
        dp::STATE => r.set("state", OnOff::from(on)),
        dp::CHILD_LOCK => r.set("child_lock", if on { "LOCK" } else { "UNLOCK" }),
        dp::EXTERNAL_TEMP => r.set("external_temperature", tenths_text(&value)),
        dp::AWAY_DAYS => r.set("away_preset_days", value),
        dp::AWAY_TEMP => r.set("away_preset_temperature", value),
        dp::TEMP_CALIBRATION => r.set("local_temperature_calibration", tenths_text(&value)),
        dp::HYSTERESIS => r.set("hysteresis", tenths_text(&value)),
        dp::PROTECTION_HYSTERESIS => r.set("hysteresis_for_protection", value),
        dp::PROTECTION_MAX_TEMP => r.set("max_temperature_for_protection", value),
        dp::PROTECTION_MIN_TEMP => r.set("min_temperature_for_protection", value),
        dp::MAX_TEMP => r.set("max_temperature", value),
        dp::MIN_TEMP => r.set("min_temperature", value),
        dp::HEATING_SETPOINT => r.set("current_heating_setpoint", tenths_text(&value)),
        dp::LOCAL_TEMP => r.set("local_temperature", tenths_text(&value)),
        dp::SENSOR | dp::POWER_ON_BEHAVIOR | dp::WEEK_FORMAT | dp::MODE => {
            let (key, names): (&str, &[&str]) = match dp {
                dp::SENSOR => ("sensor_type", &SENSORS),
                dp::POWER_ON_BEHAVIOR => ("power_on_behavior", &POWER_ON_BEHAVIORS),
                dp::WEEK_FORMAT => ("week", &WEEK_FORMATS),
                _ => ("system_mode", &MODES),
            };
            if let Some(name) = indexed(names, &value) {
                r.set(key, name);
            }
        }
        dp::ALARM => r.set("alarm", js::number(&value) > 0.0),
        _ => {
            tracing::debug!("Unrecognized DP #{dp} with data {value}");
            return None;
        }
    }
    Some(r)
}

/// `legacy.fromZigbee.hy_thermostat`
pub fn fz_hy_thermostat() -> FromZigbee {
    let types = command_types(["dataReport", "dataResponse"]);
    fz(CLUSTER, types, vec![], Arc::new(|msg, _| hy(msg)))
}

/// `{name: index}[value]` sent as an enum: an unknown name is `undefined`, sent as 0.
fn send_lookup(dp: u8, names: &[&str], value: &Json) -> Result<Action> {
    let index = value
        .as_str()
        .and_then(|v| names.iter().position(|n| *n == v))
        .unwrap_or_default();
    send_enum(dp, u8::try_from(index)?)
}

/// One key of `legacy.toZigbee.hy_thermostat`.
fn set(key: &str, value: &Json) -> Result<Action> {
    let is = |s: &str| value.as_str() == Some(s);
    match key {
        "max_temperature_protection" => send_bool(dp::MAX_TEMP_PROTECTION, is("ON")),
        "min_temperature_protection" => send_bool(dp::MIN_TEMP_PROTECTION, is("ON")),
        "state" => send_bool(dp::STATE, is("ON")),
        "child_lock" => send_bool(dp::CHILD_LOCK, is("LOCK")),
        "away_preset_days" => send_value(dp::AWAY_DAYS, value),
        "away_preset_temperature" => send_value(dp::AWAY_TEMP, value),
        "local_temperature_calibration" => {
            let n = js::math_round(js::number(value) * 10.0);
            send_value(dp::TEMP_CALIBRATION, &json!(unsigned(n)))
        }
        "hysteresis" => send_value(dp::HYSTERESIS, &round_tenths(value)),
        "hysteresis_for_protection" => send_value(dp::PROTECTION_HYSTERESIS, value),
        "max_temperature_for_protection" => send_value(dp::PROTECTION_MAX_TEMP, value),
        "min_temperature_for_protection" => send_value(dp::PROTECTION_MIN_TEMP, value),
        "max_temperature" => send_value(dp::MAX_TEMP, value),
        "min_temperature" => send_value(dp::MIN_TEMP, value),
        "current_heating_setpoint" => send_value(dp::HEATING_SETPOINT, &round_tenths(value)),
        "sensor_type" => send_lookup(dp::SENSOR, &SENSORS, value),
        "power_on_behavior" => send_lookup(dp::POWER_ON_BEHAVIOR, &POWER_ON_BEHAVIORS, value),
        "week" => send_enum(dp::WEEK_FORMAT, week_key(value)),
        "system_mode" => send_lookup(dp::MODE, &MODES, value),
        _ => bail!("Unhandled key {key}"),
    }
}

/// `legacy.toZigbee.hy_thermostat`
pub fn tz_hy_thermostat() -> ToZigbee {
    ToZigbee::new([
        "child_lock",
        "current_heating_setpoint",
        "local_temperature_calibration",
        "max_temperature_protection",
        "min_temperature_protection",
        "state",
        "hysteresis",
        "hysteresis_for_protection",
        "max_temperature_for_protection",
        "min_temperature_for_protection",
        "max_temperature",
        "min_temperature",
        "sensor_type",
        "power_on_behavior",
        "week",
        "system_mode",
        "away_preset_days",
        "away_preset_temperature",
    ])
    .on_set(|key, value, _| actions(vec![set(key, value)?]))
}
