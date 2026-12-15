//! `legacy.fromZigbee.zs_thermostat` and the `legacy.toZigbee.zs_thermostat_*` converters
//! (Lidl 368308_2010): temperatures in half degrees.

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Result, bail};
use serde_json::{Value as Json, json};

use super::super::super::CLUSTER;
use super::super::first_dp_value;
use super::{actions, done, send_bool, send_enum, send_raw, send_value, tz};
use crate::converters::fz;
use crate::number::number_json;
use crate::utils::assert_number;
use crate::{
    Action, FromZigbee, Meta, Payload, PayloadExt, SetMeta, ToZigbee, ZclMessage, command_types,
};
use protocol::js;
use protocol::types::OnOff;

/// The `zs*` datapoints.
mod dp {
    pub const MODE: u8 = 2;
    pub const HEATING_SETPOINT: u8 = 16;
    pub const LOCAL_TEMP: u8 = 24;
    pub const BATTERY_VOLTAGE: u8 = 35;
    pub const CHILD_LOCK: u8 = 40;
    pub const COMFORT_TEMP: u8 = 101;
    pub const ECO_TEMP: u8 = 102;
    pub const AWAY_SETTING: u8 = 103;
    pub const TEMP_CALIBRATION: u8 = 104;
    pub const HEATING_SETPOINT_AUTO: u8 = 105;
    pub const BINARY_ONE: u8 = 106;
    pub const BINARY_TWO: u8 = 107;
    pub const SCHEDULE_MONDAY: u8 = 109;
    pub const SCHEDULE_SUNDAY: u8 = 115;
    pub const OPENWINDOW_TEMP: u8 = 116;
    pub const OPENWINDOW_TIME: u8 = 117;
}

/// The days of the schedule datapoints, Monday first.
const DAYS: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];
/// The boost setpoint (30 °C)
const BOOST: f64 = 60.0;
/// The setpoint of `manual` / `heat` without a stored one (21.5 °C)
const DEFAULT_SETPOINT: f64 = 43.0;
/// The modes of datapoint 2
const SCHEDULE: u8 = 0;
const MANUAL: u8 = 1;
const HOLIDAY: u8 = 2;

/// `globalStore` `current_heating_setpoint` per endpoint: the last reported one below boost.
const STORE_KEY: &str = "zs_current_heating_setpoint";

fn store_setpoint(meta: &Meta, endpoint: u8, set: Option<String>) -> Option<String> {
    meta.store.with(
        meta.device.ieee_addr,
        STORE_KEY,
        |m: &mut HashMap<u8, String>| {
            if let Some(s) = set {
                m.insert(endpoint, s);
            }
            m.get(&endpoint).cloned()
        },
    )
}

/// `(value / 2).toFixed(1)`
fn halves(value: &Json) -> String {
    half(js::number(value))
}

fn half(n: f64) -> String {
    js::to_fixed(n / 2.0, 1)
}

/// `value[i]` of a raw datapoint as a number (`undefined` past its end: NaN).
fn at(value: &Json, i: usize) -> f64 {
    value.get(i).map_or(f64::NAN, js::number)
}

/// The 9 temperatures and 8 switch times of a day: `{<day>_temp_<i>, <day>_hour_<i>,
/// <day>_minute_<i>}`, times in quarter hours.
fn schedule(r: &mut Payload, value: &Json) {
    let day = value
        .get(0)
        .and_then(Json::as_u64)
        .and_then(|d| usize::try_from(d).ok()?.checked_sub(1))
        .and_then(|d| DAYS.get(d))
        .copied()
        .unwrap_or("undefined");
    let pad = |n: f64| format!("{:0>2}", js::number_to_string(n));
    for i in 1..=9 {
        r.set(&format!("{day}_temp_{i}"), half(at(value, (i - 1) * 2 + 1)));
        if i != 9 {
            let time = at(value, (i - 1) * 2 + 2);
            r.set(&format!("{day}_hour_{i}"), pad((time / 4.0).floor()));
            r.set(&format!("{day}_minute_{i}"), pad((time % 4.0) * 15.0));
        }
    }
}

/// `legacy.fromZigbee.zs_thermostat`: the first datapoint.
fn zs(msg: &ZclMessage, meta: &Meta) -> Option<Payload> {
    let (dp, value) = first_dp_value(msg)?;
    let n = js::number(&value);
    let mut r = Payload::new();
    match dp {
        dp::CHILD_LOCK => {
            r.set(
                "child_lock",
                if js::truthy(&value) { "LOCK" } else { "UNLOCK" },
            );
        }
        dp::HEATING_SETPOINT => {
            if value.as_f64() == Some(0.0) {
                r.set("system_mode", "off");
            }
            if n == BOOST && value.is_number() {
                r.set("system_mode", "heat");
                r.set("preset", "boost");
            }
            let setpoint = halves(&value);
            if n > 0.0 && n < BOOST {
                store_setpoint(meta, msg.endpoint, Some(setpoint.clone()));
            }
            r.set("current_heating_setpoint", setpoint);
        }
        dp::HEATING_SETPOINT_AUTO => r.set("current_heating_setpoint_auto", halves(&value)),
        dp::OPENWINDOW_TEMP => r.set("detectwindow_temperature", halves(&value)),
        dp::OPENWINDOW_TIME => r.set("detectwindow_timeminute", value),
        dp::LOCAL_TEMP => r.set("local_temperature", js::to_fixed(n / 10.0, 1)),
        dp::BATTERY_VOLTAGE => r.set("voltage", number_json(js::math_round(n * 10.0))),
        dp::TEMP_CALIBRATION => {
            let n = if n > 55.0 { n - 4_294_967_296.0 } else { n };
            r.set("local_temperature_calibration", js::to_fixed(n / 10.0, 1));
        }
        dp::BINARY_ONE => r.set("binary_one", OnOff::from(js::truthy(&value))),
        dp::BINARY_TWO => r.set("binary_two", OnOff::from(js::truthy(&value))),
        dp::COMFORT_TEMP => r.set("comfort_temperature", halves(&value)),
        dp::ECO_TEMP => r.set("eco_temperature", halves(&value)),
        dp::MODE => {
            let (system_mode, away, preset) = match value.as_u64() {
                Some(1) => ("heat", OnOff::Off, "manual"),
                Some(2) => ("auto", OnOff::On, "holiday"),
                Some(0) => ("auto", OnOff::Off, "schedule"),
                _ => {
                    tracing::warn!("Preset {value} is not recognized.");
                    return None;
                }
            };
            r.set("system_mode", system_mode);
            r.set("away_mode", away);
            r.set("preset", preset);
        }
        dp::SCHEDULE_MONDAY..=dp::SCHEDULE_SUNDAY => schedule(&mut r, &value),
        dp::AWAY_SETTING => {
            let keys = [
                "away_preset_year",
                "away_preset_month",
                "away_preset_day",
                "away_preset_hour",
                "away_preset_minute",
            ];
            for (i, key) in keys.into_iter().enumerate() {
                if let Some(v) = value.get(i) {
                    r.set(key, v.clone());
                }
            }
            r.set("away_preset_temperature", half(at(&value, 5)));
            let high = f64::from(js::to_int32(at(&value, 6)) << 8);
            r.set("away_preset_days", number_json(high + at(&value, 7)));
        }
        _ => {
            tracing::debug!("Unrecognized DP #{dp} with data {value}");
            return None;
        }
    }
    Some(r)
}

/// `legacy.fromZigbee.zs_thermostat`
pub fn fz_zs_thermostat() -> FromZigbee {
    let types = command_types(["dataResponse", "dataReport"]);
    fz(CLUSTER, types, vec![], Arc::new(zs))
}

/// `legacy.toZigbee.zs_thermostat_child_lock`
pub fn tz_zs_thermostat_child_lock() -> ToZigbee {
    tz("child_lock", |v| {
        send_bool(dp::CHILD_LOCK, v.as_str() == Some("LOCK"))
    })
}

/// `legacy.toZigbee.zs_thermostat_binary_one`
pub fn tz_zs_thermostat_binary_one() -> ToZigbee {
    tz("binary_one", |v| {
        send_bool(dp::BINARY_ONE, v.as_str() == Some("ON"))
    })
}

/// `legacy.toZigbee.zs_thermostat_binary_two`
pub fn tz_zs_thermostat_binary_two() -> ToZigbee {
    tz("binary_two", |v| {
        send_bool(dp::BINARY_TWO, v.as_str() == Some("ON"))
    })
}

/// `Math.round(value * 2)` of a number
fn doubled(value: &Json) -> Result<f64> {
    Ok(js::math_round(assert_number(value, None)? * 2.0))
}

/// [`doubled`], within `1..=59`
fn setpoint(dp: u8, value: &Json) -> Result<Action> {
    send_value(dp, &json!(doubled(value)?.clamp(1.0, 59.0)))
}

/// `legacy.toZigbee.zs_thermostat_current_heating_setpoint`
pub fn tz_zs_thermostat_current_heating_setpoint() -> ToZigbee {
    tz("current_heating_setpoint", |v| {
        setpoint(dp::HEATING_SETPOINT, v)
    })
}

/// `legacy.toZigbee.zs_thermostat_current_heating_setpoint_auto`
pub fn tz_zs_thermostat_current_heating_setpoint_auto() -> ToZigbee {
    tz("current_heating_setpoint_auto", |v| {
        setpoint(dp::HEATING_SETPOINT_AUTO, v)
    })
}

/// `legacy.toZigbee.zs_thermostat_openwindow_temp`
pub fn tz_zs_thermostat_openwindow_temp() -> ToZigbee {
    tz("detectwindow_temperature", |v| {
        setpoint(dp::OPENWINDOW_TEMP, v)
    })
}

/// `legacy.toZigbee.zs_thermostat_comfort_temp`
pub fn tz_zs_thermostat_comfort_temp() -> ToZigbee {
    tz("comfort_temperature", |v| {
        send_value(dp::COMFORT_TEMP, &json!(doubled(v)?))
    })
}

/// `legacy.toZigbee.zs_thermostat_eco_temp`
pub fn tz_zs_thermostat_eco_temp() -> ToZigbee {
    tz("eco_temperature", |v| {
        send_value(dp::ECO_TEMP, &json!(doubled(v)?))
    })
}

/// `legacy.toZigbee.zs_thermostat_openwindow_time`
pub fn tz_zs_thermostat_openwindow_time() -> ToZigbee {
    tz("detectwindow_timeminute", |v| {
        send_value(dp::OPENWINDOW_TIME, v)
    })
}

/// Manual mode with the stored setpoint (21.5 °C without one).
fn manual(set: &SetMeta) -> Result<Vec<Action>> {
    let stored = match set.target {
        crate::ConvertTarget::Endpoint(_) => store_setpoint(&set.meta, set.endpoint_id(), None),
        crate::ConvertTarget::Group(_) => None,
    };
    let temp = stored
        .filter(|s| !s.is_empty())
        .map_or(DEFAULT_SETPOINT, |s| {
            js::math_round(js::number(&json!(s)) * 2.0)
        });
    Ok(vec![
        send_enum(dp::MODE, MANUAL)?,
        send_value(dp::HEATING_SETPOINT, &json!(temp))?,
    ])
}

/// `legacy.toZigbee.zs_thermostat_preset_mode`: `boost` is manual at 30 °C, an unknown preset
/// is sent as 0.
pub fn tz_zs_thermostat_preset_mode() -> ToZigbee {
    ToZigbee::new(["preset"]).on_set(|_, value, set| {
        actions(match value.as_str() {
            Some("boost") => vec![
                send_enum(dp::MODE, MANUAL)?,
                send_value(dp::HEATING_SETPOINT, &json!(BOOST))?,
            ],
            Some("manual") => manual(set)?,
            Some("holiday") => vec![send_enum(dp::MODE, HOLIDAY)?],
            _ => vec![send_enum(dp::MODE, SCHEDULE)?],
        })
    })
}

/// `legacy.toZigbee.zs_thermostat_system_mode`
pub fn tz_zs_thermostat_system_mode() -> ToZigbee {
    ToZigbee::new(["system_mode"]).on_set(|_, value, set| {
        actions(match value.as_str() {
            Some("off") => vec![
                send_enum(dp::MODE, MANUAL)?,
                send_value(dp::HEATING_SETPOINT, &json!(0))?,
            ],
            Some("auto") => vec![send_enum(dp::MODE, SCHEDULE)?],
            Some("heat") => manual(set)?,
            _ => vec![],
        })
    })
}

/// `legacy.toZigbee.zs_thermostat_local_temperature_calibration`: tenths, two's complement.
pub fn tz_zs_thermostat_local_temperature_calibration() -> ToZigbee {
    tz("local_temperature_calibration", |v| {
        let n = assert_number(v, None)?;
        let n = if n > 0.0 {
            n * 10.0
        } else if n < 0.0 {
            n * 10.0 + 4_294_967_296.0
        } else {
            n
        };
        send_value(dp::TEMP_CALIBRATION, &json!(n))
    })
}

/// `value[key]`, else the state's (also `null`), else `default`; `nullable`: a `null` of the
/// value counts (herdsman's `!== undefined` rather than `!= null`).
fn field(value: &Json, state: &Payload, key: &str, nullable: bool, default: f64) -> f64 {
    match value.get(key) {
        Some(v) if nullable || !v.is_null() => js::number(v),
        _ => state.get(key).map_or(default, js::number),
    }
}

/// `v` unless it is out of `min..=max` (NaN stays)
fn within(v: f64, min: f64, max: f64, default: f64) -> f64 {
    if v < min || v > max { default } else { v }
}

/// `legacy.toZigbee.zs_thermostat_away_setting`: `{away_preset_year, .._month, .._day, .._hour,
/// .._minute, .._temperature, .._days}`, each else from the state. herdsman's day limit is
/// `NaN` (the month of an empty list), so only days below 1 are corrected.
pub fn tz_zs_thermostat_away_setting() -> ToZigbee {
    ToZigbee::new(["away_setting"]).on_set(|_, value, set| {
        if value.is_null() {
            bail!("Cannot read properties of null (reading 'away_preset_year')");
        }
        let f = |key: &str| field(value, set.meta.state, key, false, 0.0);
        let day = f("away_preset_day");
        let days = js::to_int32(within(f("away_preset_days"), 1.0, 9999.0, 1.0));
        let result = [
            within(f("away_preset_year"), 17.0, 99.0, 17.0),
            within(f("away_preset_month"), 1.0, 12.0, 1.0),
            if day < 1.0 { 1.0 } else { day },
            within(f("away_preset_hour"), 0.0, 23.0, 0.0),
            within(f("away_preset_minute"), 0.0, 59.0, 0.0),
            within(f("away_preset_temperature"), 0.5, 29.5, 17.0) * 2.0,
        ];
        let mut bytes: Vec<u8> = result.map(|v| js::to_uint8(js::math_round(v))).to_vec();
        bytes.extend([
            js::to_uint8(f64::from((days & 0xff00) >> 8)),
            js::to_uint8(f64::from(days & 0xff)),
        ]);
        done(send_raw(dp::AWAY_SETTING, &bytes)?)
    })
}

/// `legacy.toZigbee.zs_thermostat_local_schedule`: `<day>: {<day>_temp_<i>, <day>_hour_<i>,
/// <day>_minute_<i>}`, each else from the state.
pub fn tz_zs_thermostat_local_schedule() -> ToZigbee {
    ToZigbee::new(DAYS).on_set(|key, value, set| {
        if value.is_null() {
            bail!("Cannot read properties of null (reading '{key}_temp_1')");
        }
        let Some(index) = DAYS.iter().position(|d| *d == key) else {
            return actions(vec![]);
        };
        let day = u8::try_from(index)? + 1;
        let f = |name: String, default: f64| field(value, set.meta.state, &name, true, default);
        let mut bytes = vec![day];
        for i in 1..=9 {
            let temp = within(f(format!("{key}_temp_{i}"), 17.0), 0.5, 29.5, 17.0);
            bytes.push(js::to_uint8(js::math_round(temp * 2.0)));
            if i != 9 {
                let h = f(format!("{key}_hour_{i}"), 0.0);
                let m = f(format!("{key}_minute_{i}"), 0.0);
                let rt = h * 4.0 + m / 15.0;
                bytes.push(js::to_uint8(js::math_round(rt.clamp(1.0, 96.0))));
            }
        }
        done(send_raw(dp::SCHEDULE_MONDAY + day - 1, &bytes)?)
    })
}
