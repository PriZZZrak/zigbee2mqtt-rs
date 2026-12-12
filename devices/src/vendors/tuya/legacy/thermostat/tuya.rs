//! `legacy.fromZigbee.tuya_thermostat` and the `legacy.toZigbee.tuya_thermostat_*` converters
//! (Moes HY368 and its many rebrands, Siterwell GS361A-H04, ...).

use std::sync::Arc;

use anyhow::{Result, anyhow, bail};
use serde_json::{Value as Json, json};

use super::super::super::CLUSTER;
use super::super::super::datapoints::data_value;
use super::super::{dp_of, dp_values};
use super::{
    ModeTable, ThermostatMeta, WEEK_FORMATS, byte, done, dp, indexed, key_of, name_of, programming,
    send_bool, send_enum, send_raw, send_value, tenths, tz, unsigned,
};
use crate::converters::fz;
use crate::utils::assert_number;
use crate::{
    Action, FromZigbee, Payload, PayloadExt, SetResult, ToZigbee, ZclMessage, command_types,
};
use protocol::js;
use protocol::types::OnOff;

/// `fanModes`
const FAN_MODES: [&str; 4] = ["low", "medium", "high", "auto"];
/// `thermostatSystemModes3`
const SYSTEM_MODES_3: [&str; 3] = ["auto", "heat", "off"];
/// `thermostatForceMode`
const FORCE_MODES: [&str; 3] = ["normal", "open", "close"];

fn on_off(value: &Json) -> OnOff {
    OnOff::from(js::truthy(value))
}

/// The 6 schedule entries of datapoints 112 / 113, `[hour, minute, temperature] x 6`; bit 6 of
/// the hour marks the current one.
fn schedule_items(value: &Json) -> Option<(Json, String)> {
    let bytes = value.as_array()?;
    let at = |i: usize| bytes.get(i).and_then(Json::as_u64);
    let mut items = Vec::new();
    let mut programming = Vec::new();
    for i in 0..6 {
        let hour = at(i * 3).unwrap_or_default();
        // `item.minute.toString()` throws when the entry is missing
        let minute = at(i * 3 + 1)?;
        let temperature = at(i * 3 + 2)?;
        let mut item = json!({"hour": hour & 0x3f, "minute": minute, "temperature": temperature});
        if hour & 0x40 != 0 {
            item["current"] = json!(true);
        }
        programming.push(format!("{:02}:{minute:02}/{temperature}°C", hour & 0x3f));
        items.push(item);
    }
    Some((Json::Array(items), programming.join(" ")))
}

/// `legacy.fromZigbee.tuya_thermostat`: the first datapoint of the message.
fn thermostat(msg: &ZclMessage, meta: &ThermostatMeta) -> Option<Payload> {
    let dp_value = dp_values(msg).next()?;
    let dp = dp_of(dp_value)?;
    let value = data_value(dp_value);
    let mut r = Payload::new();
    match dp {
        dp::WINDOW_OPEN => r.set("window_open", value),
        dp::WINDOW_DETECTION => {
            let at = |i: usize| value.get(i).cloned();
            r.set("window_detection", on_off(&at(0).unwrap_or_default()));
            let mut params = Payload::new();
            if let Some(t) = at(1) {
                params.set("temperature", t);
            }
            if let Some(m) = at(2) {
                params.set("minutes", m);
            }
            r.set("window_detection_params", Json::Object(params));
        }
        dp::SCHEDULE_WORKDAY | dp::SCHEDULE_HOLIDAY => {
            let (items, programming) = schedule_items(&value)?;
            let (key, text) = if dp == dp::SCHEDULE_WORKDAY {
                ("workdays", "workdays_schedule")
            } else {
                ("holidays", "holidays_schedule")
            };
            r.set(key, items);
            r.set(text, programming);
        }
        dp::CHILD_LOCK => r.set(
            "child_lock",
            if js::truthy(&value) { "LOCK" } else { "UNLOCK" },
        ),
        dp::SITERWELL_WINDOW_DETECTION => r.set("window_detection", on_off(&value)),
        dp::VALVE_DETECTION => r.set("valve_detection", on_off(&value)),
        dp::AUTO_LOCK => r.set(
            "auto_lock",
            if js::truthy(&value) { "AUTO" } else { "MANUAL" },
        ),
        dp::HEATING_SETPOINT => r.set("current_heating_setpoint", tenths(&value)),
        dp::LOCAL_TEMP => r.set("local_temperature", tenths(&value)),
        dp::TEMP_CALIBRATION => r.set("local_temperature_calibration", tenths(&value)),
        dp::BATTERY => r.set("battery", value),
        dp::BATTERY_LOW => r.set("battery_low", value),
        dp::MIN_TEMP => r.set("min_temperature", value),
        dp::MAX_TEMP => r.set("max_temperature", value),
        dp::BOOST_TIME => r.set("boost_time", value),
        dp::COMFORT_TEMP => r.set("comfort_temperature", value),
        dp::ECO_TEMP => r.set("eco_temperature", value),
        dp::VALVE_POS => {
            let running = if js::truthy(&value) { "heat" } else { "idle" };
            r.set("position", value);
            r.set("running_state", running);
        }
        dp::AWAY_TEMP => r.set("away_preset_temperature", value),
        dp::AWAY_DAYS => r.set("away_preset_days", value),
        dp::MODE => {
            let Some(preset) = name_of(&meta.presets, &value) else {
                tracing::warn!("TRV preset {value} is not recognized.");
                return None;
            };
            r.set("preset", preset);
            r.set("away_mode", OnOff::from(preset == "away"));
            if let Some(mode) = name_of(&meta.preset_to_system_mode, &value) {
                r.set("system_mode", mode);
            }
        }
        dp::FAN_MODE => {
            if let Some(mode) = indexed(&FAN_MODES, &value) {
                r.set("fan_mode", mode);
            }
        }
        dp::FORCE_MODE => {
            if let Some(mode) = indexed(&SYSTEM_MODES_3, &value) {
                r.set("system_mode", mode);
            }
            if let Some(force) = indexed(&FORCE_MODES, &value) {
                r.set("force", force);
            }
        }
        dp::WEEK_FORMAT => {
            if let Some(week) = indexed(&WEEK_FORMATS, &value) {
                r.set("week", week);
            }
        }
        _ => tracing::debug!("Unrecognized DP #{dp} with data {dp_value}"),
    }
    Some(r)
}

/// `legacy.fromZigbee.tuya_thermostat` with the definition's presets
/// (`meta.tuyaThermostatPreset`, `tuyaThermostatPresetToSystemMode`).
pub fn fz_tuya_thermostat(meta: ThermostatMeta) -> FromZigbee {
    let types = command_types(["dataResponse", "dataReport"]);
    fz(
        CLUSTER,
        types,
        vec![],
        Arc::new(move |msg, _| thermostat(msg, &meta)),
    )
}

/// `legacy.toZigbee.tuya_thermostat_child_lock`
pub fn tz_tuya_thermostat_child_lock() -> ToZigbee {
    tz("child_lock", |v| {
        send_bool(dp::CHILD_LOCK, v.as_str() == Some("LOCK"))
    })
}

/// `legacy.toZigbee.tuya_thermostat_window_detection`: a raw datapoint.
pub fn tz_tuya_thermostat_window_detection() -> ToZigbee {
    tz("window_detection", |v| {
        send_raw(dp::WINDOW_DETECTION, &[u8::from(v.as_str() == Some("ON"))])
    })
}

/// `legacy.toZigbee.siterwell_thermostat_window_detection`
pub fn tz_siterwell_thermostat_window_detection() -> ToZigbee {
    tz("window_detection", |v| {
        send_bool(dp::SITERWELL_WINDOW_DETECTION, v.as_str() == Some("ON"))
    })
}

/// `legacy.toZigbee.tuya_thermostat_valve_detection`
pub fn tz_tuya_thermostat_valve_detection() -> ToZigbee {
    tz("valve_detection", |v| {
        send_bool(dp::VALVE_DETECTION, v.as_str() == Some("ON"))
    })
}

/// `legacy.toZigbee.tuya_thermostat_auto_lock`
pub fn tz_tuya_thermostat_auto_lock() -> ToZigbee {
    tz("auto_lock", |v| {
        send_bool(dp::AUTO_LOCK, v.as_str() == Some("AUTO"))
    })
}

/// `legacy.toZigbee.tuya_thermostat_current_heating_setpoint`: tenths of a degree.
pub fn tz_tuya_thermostat_current_heating_setpoint() -> ToZigbee {
    tz("current_heating_setpoint", |v| {
        let temp = js::math_round(assert_number(v, None)? * 10.0);
        send_value(dp::HEATING_SETPOINT, &json!(temp))
    })
}

/// `legacy.toZigbee.tuya_thermostat_calibration`: tenths of a degree, two's complement.
pub fn tz_tuya_thermostat_calibration() -> ToZigbee {
    tz("local_temperature_calibration", |v| {
        let temp = js::math_round(assert_number(v, None)? * 10.0);
        send_value(dp::TEMP_CALIBRATION, &json!(unsigned(temp)))
    })
}

/// `legacy.toZigbee.tuya_thermostat_min_temp`
pub fn tz_tuya_thermostat_min_temp() -> ToZigbee {
    tz("min_temperature", |v| send_value(dp::MIN_TEMP, v))
}

/// `legacy.toZigbee.tuya_thermostat_max_temp`
pub fn tz_tuya_thermostat_max_temp() -> ToZigbee {
    tz("max_temperature", |v| send_value(dp::MAX_TEMP, v))
}

/// `legacy.toZigbee.tuya_thermostat_boost_time`
pub fn tz_tuya_thermostat_boost_time() -> ToZigbee {
    tz("boost_time", |v| send_value(dp::BOOST_TIME, v))
}

/// `legacy.toZigbee.tuya_thermostat_comfort_temp`
pub fn tz_tuya_thermostat_comfort_temp() -> ToZigbee {
    tz("comfort_temperature", |v| send_value(dp::COMFORT_TEMP, v))
}

/// `legacy.toZigbee.tuya_thermostat_eco_temp`
pub fn tz_tuya_thermostat_eco_temp() -> ToZigbee {
    tz("eco_temperature", |v| send_value(dp::ECO_TEMP, v))
}

/// `legacy.toZigbee.tuya_thermostat_away_preset`
pub fn tz_tuya_thermostat_away_preset() -> ToZigbee {
    ToZigbee::new(["away_preset_temperature", "away_preset_days"]).on_set(|key, value, _| {
        let dp = if key == "away_preset_days" {
            dp::AWAY_DAYS
        } else {
            dp::AWAY_TEMP
        };
        done(send_value(dp, value)?)
    })
}

/// A mode of `names` (by its index) sent as an enum, else `error`.
fn send_named(dp: u8, names: &[&str], value: &Json, error: &str) -> Result<Action> {
    let index = value
        .as_str()
        .and_then(|v| names.iter().position(|n| *n == v))
        .ok_or_else(|| anyhow!("{error} {} is not recognized.", js::string(value)))?;
    send_enum(dp, u8::try_from(index)?)
}

/// `legacy.toZigbee.tuya_thermostat_fan_mode`
pub fn tz_tuya_thermostat_fan_mode() -> ToZigbee {
    tz("fan_mode", |v| {
        send_named(dp::FAN_MODE, &FAN_MODES, v, "TRV fan mode")
    })
}

/// `legacy.toZigbee.tuya_thermostat_force`
pub fn tz_tuya_thermostat_force() -> ToZigbee {
    tz("force", |v| {
        send_named(dp::FORCE_MODE, &FORCE_MODES, v, "TRV force mode")
    })
}

/// A mode of the definition's `table` sent as an enum, else `error`.
fn send_mode(dp: u8, table: &ModeTable, value: &Json, error: &str) -> Result<SetResult> {
    let Some(id) = key_of(table, value) else {
        bail!("{error} {} is not recognized.", js::string(value));
    };
    done(send_enum(dp, id)?)
}

/// `legacy.toZigbee.tuya_thermostat_system_mode` (`meta.tuyaThermostatSystemMode`)
pub fn tz_tuya_thermostat_system_mode(meta: ThermostatMeta) -> ToZigbee {
    ToZigbee::new(["system_mode"]).on_set(move |_, value, _| {
        send_mode(dp::MODE, &meta.system_modes, value, "TRV system mode")
    })
}

/// `legacy.toZigbee.tuya_thermostat_force_to_mode`: the system mode on the force datapoint.
pub fn tz_tuya_thermostat_force_to_mode(meta: ThermostatMeta) -> ToZigbee {
    ToZigbee::new(["system_mode"]).on_set(move |_, value, _| {
        send_mode(dp::FORCE_MODE, &meta.system_modes, value, "TRV system mode")
    })
}

/// `legacy.toZigbee.tuya_thermostat_preset` (`meta.tuyaThermostatPreset`)
pub fn tz_tuya_thermostat_preset(meta: ThermostatMeta) -> ToZigbee {
    ToZigbee::new(["preset"])
        .on_set(move |_, value, _| send_mode(dp::MODE, &meta.presets, value, "TRV preset"))
}

/// `legacy.toZigbee.tuya_thermostat_away_mode`: `ON` is the away preset, `OFF` the schedule
/// preset.
pub fn tz_tuya_thermostat_away_mode(meta: ThermostatMeta) -> ToZigbee {
    ToZigbee::new(["away_mode"]).on_set(move |_, value, _| {
        let Some(away) = key_of(&meta.presets, &json!("away")) else {
            bail!("TRV preset {} is not recognized.", js::string(value));
        };
        let preset = if value.as_str() == Some("ON") {
            Some(away)
        } else {
            key_of(&meta.presets, &json!("schedule"))
        };
        Ok(SetResult {
            actions: preset
                .map(|p| send_enum(dp::MODE, p))
                .transpose()?
                .into_iter()
                .collect(),
            state: Payload::new(),
        })
    })
}

/// `legacy.toZigbee.tuya_thermostat_window_detect`: `{detect, temperature, minutes}`.
pub fn tz_tuya_thermostat_window_detect() -> ToZigbee {
    tz("window_detect", |v| {
        let Some(detect) = v.get("detect").and_then(Json::as_str) else {
            bail!("value.detect.toUpperCase is not a function");
        };
        let detect = u8::from(detect.to_uppercase() == "ON");
        let at = |k: &str| byte(v.get(k).unwrap_or(&Json::Null));
        send_raw(
            dp::WINDOW_DETECTION,
            &[detect, at("temperature"), at("minutes")],
        )
    })
}

/// `Buffer.from(payload)` of a sparse array: the holes are 0.
fn sparse(payload: &[Option<u8>]) -> Vec<u8> {
    let len = payload
        .iter()
        .rposition(Option::is_some)
        .map_or(0, |i| i + 1);
    payload[..len]
        .iter()
        .map(|b| b.unwrap_or_default())
        .collect()
}

/// `legacy.toZigbee.tuya_thermostat_schedule`: `{workdays | holidays: [{hour, minute,
/// temperature} x 6]}`, a value out of range is left out (0).
pub fn tz_tuya_thermostat_schedule() -> ToZigbee {
    ToZigbee::new(["schedule"]).on_set(|_, value, _| {
        let Some((prob, items)) = value.as_object().and_then(|o| o.iter().next()) else {
            return Ok(SetResult::default());
        };
        let dp = match prob.as_str() {
            "workdays" => dp::SCHEDULE_WORKDAY,
            "holidays" => dp::SCHEDULE_HOLIDAY,
            _ => return Ok(SetResult::default()),
        };
        let mut payload = [None; 18];
        for i in 0..6 {
            let Some(item) = items.get(i).filter(|i| !i.is_null()) else {
                bail!("Cannot read properties of undefined (reading 'hour')");
            };
            let field = |k: &str| item.get(k).cloned().unwrap_or_default();
            let checks = [
                ("hour", 0.0, 24.0),
                ("minute", 0.0, 60.0),
                ("temperature", 5.0, 35.0),
            ];
            for (j, (k, min, max)) in checks.into_iter().enumerate() {
                let v = field(k);
                let n = js::number(&v);
                if n >= min && n < max {
                    payload[i * 3 + j] = Some(byte(&v));
                }
            }
        }
        done(send_raw(dp, &sparse(&payload))?)
    })
}

/// `legacy.toZigbee.tuya_thermostat_schedule_programming_mode`: `"06:00/20°C 08:00/15°C .."`,
/// 6 entries.
pub fn tz_tuya_thermostat_schedule_programming_mode() -> ToZigbee {
    ToZigbee::new(["workdays_schedule", "holidays_schedule"]).on_set(|key, value, _| {
        let dp = if key == "workdays_schedule" {
            dp::SCHEDULE_WORKDAY
        } else {
            dp::SCHEDULE_HOLIDAY
        };
        let Some(text) = value.as_str() else {
            bail!("value.split is not a function");
        };
        let payload = programming(text, " ", 6, 1.0)?;
        done(send_raw(dp, &payload)?)
    })
}

/// `legacy.toZigbee.tuya_thermostat_week`: an unknown value is sent as 0.
pub fn tz_tuya_thermostat_week() -> ToZigbee {
    ToZigbee::new(["week"]).on_set(|_, value, _| {
        // herdsman's lookup: an unknown value is `undefined`, sent as 0
        let week = value
            .as_str()
            .and_then(|v| WEEK_FORMATS.iter().position(|w| *w == v))
            .unwrap_or_default();
        let mut state = Payload::new();
        state.set("week", value.clone());
        Ok(SetResult {
            actions: vec![send_enum(dp::WEEK_FORMAT, u8::try_from(week)?)?],
            state,
        })
    })
}

/// A [`ModeTable`] of names by index (`{0: names[0], 1: names[1], ..}`).
pub fn mode_table(names: &[&str]) -> ModeTable {
    names
        .iter()
        .enumerate()
        .filter_map(|(i, n)| Some((u8::try_from(i).ok()?, (*n).to_string())))
        .collect()
}
