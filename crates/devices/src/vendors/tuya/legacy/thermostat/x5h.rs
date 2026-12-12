//! `legacy.fromZigbee.x5h_thermostat` and `legacy.toZigbee.x5h_thermostat` (X5H-GB-B).

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Result, bail};
use serde_json::{Value as Json, json};

use super::super::super::CLUSTER;
use super::super::first_dp_value;
use super::{
    WEEK_FORMATS, actions, byte, indexed, send_bool, send_enum, send_raw, send_value, tenths,
    unsigned, week_key,
};
use crate::converters::{fz, publish_after};
use crate::number::number_json;
use crate::utils::validate_value;
use crate::{
    Action, Extend, Meta, Payload, PayloadExt, RespondImpl, Responder, SetMeta, ToZigbee,
    ZclMessage, command_types,
};
use protocol::js;
use protocol::types::OnOff;

/// The `x5h*` datapoints.
mod dp {
    pub const STATE: u8 = 1;
    pub const MODE: u8 = 2;
    pub const WORKING_STATUS: u8 = 3;
    pub const SOUND: u8 = 7;
    pub const FROST_PROTECTION: u8 = 10;
    pub const SET_TEMP: u8 = 16;
    pub const SET_TEMP_CEILING: u8 = 19;
    pub const CURRENT_TEMP: u8 = 24;
    pub const TEMP_CORRECTION: u8 = 27;
    pub const WEEKLY_PROCEDURE: u8 = 30;
    pub const WORKING_DAY_SETTING: u8 = 31;
    pub const FACTORY_RESET: u8 = 39;
    pub const CHILD_LOCK: u8 = 40;
    pub const SENSOR_SELECTION: u8 = 43;
    pub const TEMP_DIFF: u8 = 101;
    pub const PROTECTION_TEMP_LIMIT: u8 = 102;
    pub const OUTPUT_REVERSE: u8 = 103;
    pub const BACKPLANE_BRIGHTNESS: u8 = 104;
}

const PRESETS: [&str; 2] = ["manual", "program"];
const SENSORS: [&str; 3] = ["internal", "external", "both"];
const BRIGHTNESS: [&str; 4] = ["off", "low", "medium", "high"];
/// The periods of the weekly schedule
const PERIODS: usize = 8;
/// The thermostat is back a minute after a factory reset.
const RESET_SECS: f64 = 60.0;
/// The pause between the temperature ceiling and the setpoint (herdsman `utils.sleep(500)`)
const PAUSE_MS: u64 = 500;

/// `globalStore` `brightnessState` / `currentHeatingSetpoint` of an endpoint.
#[derive(Clone, Copy, Default)]
struct Stored {
    brightness: Option<f64>,
    setpoint: Option<f64>,
}

fn stored<R>(meta: &Meta, endpoint: u8, f: impl FnOnce(&mut Stored) -> R) -> R {
    let ieee = meta.device.ieee_addr;
    meta.store
        .with(ieee, "x5h_thermostat", |m: &mut HashMap<u8, Stored>| {
            f(m.entry(endpoint).or_default())
        })
}

/// `"HH:MM/T"` of the 8 periods (`[hour, minute, temperature * 10 (2 bytes)]` each); a
/// missing hour or minute throws in herdsman.
fn schedule(value: &Json) -> Option<String> {
    let at = |i: usize| value.get(i).filter(|v| !v.is_null());
    let pad = |v: &Json| format!("{:0>2}", js::string(v));
    let mut periods = Vec::with_capacity(PERIODS);
    for i in 0..PERIODS {
        let (hours, minutes) = (at(i * 4)?, at(i * 4 + 1)?);
        let raw = [i * 4 + 2, i * 4 + 3].map(|j| u16::from(at(j).map_or(0, byte)));
        let temp = tenths(&json!((raw[0] << 8) | raw[1]));
        periods.push(format!(
            "{}:{}/{}",
            pad(hours),
            pad(minutes),
            js::string(&temp)
        ));
    }
    Some(periods.join(" "))
}

/// `legacy.fromZigbee.x5h_thermostat`: the first datapoint.
fn x5h(msg: &ZclMessage, meta: &Meta) -> Option<Payload> {
    let (dp, value) = first_dp_value(msg)?;
    let on = js::truthy(&value);
    let n = js::number(&value);
    let mut r = Payload::new();
    match dp {
        dp::STATE => r.set("system_mode", if on { "heat" } else { "off" }),
        dp::WORKING_STATUS => r.set("running_state", if on { "heat" } else { "idle" }),
        dp::SOUND => r.set("sound", OnOff::from(on)),
        dp::FROST_PROTECTION => r.set("frost_protection", OnOff::from(on)),
        dp::WORKING_DAY_SETTING => {
            if let Some(week) = indexed(&WEEK_FORMATS, &value) {
                r.set("week", week);
            }
        }
        dp::FACTORY_RESET => {
            if on {
                tracing::info!(
                    "The thermostat is resetting now. It will be available in 1 minute."
                );
            }
            r.set("factory_reset", OnOff::from(on));
        }
        dp::TEMP_DIFF => r.set("deadzone_temperature", tenths(&value)),
        dp::PROTECTION_TEMP_LIMIT => r.set("heating_temp_limit", value),
        dp::BACKPLANE_BRIGHTNESS => {
            // a value out of range (on a restart) keeps the last one
            let level = if (0.0..=3.0).contains(&n) {
                stored(meta, msg.endpoint, |s| s.brightness = Some(n));
                n
            } else {
                stored(meta, msg.endpoint, |s| s.brightness)
                    .filter(|b| *b != 0.0)
                    .unwrap_or(1.0)
            };
            if let Some(name) = indexed(&BRIGHTNESS, &number_json(level)) {
                r.set("brightness_state", name);
            }
        }
        dp::WEEKLY_PROCEDURE => r.set("schedule", schedule(&value)?),
        dp::CHILD_LOCK => r.set("child_lock", if on { "LOCK" } else { "UNLOCK" }),
        dp::SET_TEMP => {
            let setpoint = tenths(&value);
            let sp = setpoint.as_f64();
            stored(meta, msg.endpoint, |s| s.setpoint = sp);
            r.set("current_heating_setpoint", setpoint);
        }
        dp::SET_TEMP_CEILING => r.set("upper_temp", value),
        dp::CURRENT_TEMP => {
            let negative = js::to_int32(n) & (1 << 15) != 0;
            let temperature = if negative { n - 65536.0 + 1.0 } else { n };
            r.set("local_temperature", tenths(&json!(temperature)));
        }
        dp::TEMP_CORRECTION => r.set("local_temperature_calibration", tenths(&value)),
        dp::MODE => {
            if let Some(preset) = indexed(&PRESETS, &value) {
                r.set("preset", preset);
            }
        }
        dp::SENSOR_SELECTION => {
            if let Some(sensor) = indexed(&SENSORS, &value) {
                r.set("sensor", sensor);
            }
        }
        dp::OUTPUT_REVERSE => r.set("output_reverse", value),
        _ => {
            tracing::debug!("Unrecognized DP #{dp} with data {value}");
            return None;
        }
    }
    Some(r)
}

/// `factory_reset: "OFF"` a minute after the thermostat reports a factory reset.
fn reset_timer(msg: &ZclMessage) -> Vec<Action> {
    let Some((dp::FACTORY_RESET, value)) = first_dp_value(msg) else {
        return vec![];
    };
    if !js::truthy(&value) {
        return vec![];
    }
    let off = Payload::from_iter([("factory_reset".into(), json!("OFF"))]);
    publish_after(
        format!("factoryResetTimer_{}", msg.endpoint),
        RESET_SECS,
        off,
    )
}

/// `legacy.fromZigbee.x5h_thermostat`, with the timer ending a factory reset.
pub fn fz_x5h_thermostat() -> Extend {
    let types = command_types(["dataResponse", "dataReport"]);
    Extend {
        from_zigbee: vec![fz(CLUSTER, types.clone(), vec![], Arc::new(x5h))],
        responders: vec![Responder {
            cluster: CLUSTER.into(),
            types: types.to_vec(),
            respond: RespondImpl::Native(Arc::new(|msg, _| reset_timer(msg))),
        }],
        ..Default::default()
    }
}

/// `value.toLowerCase()` of `names`, sent as its index.
fn send_named(dp: u8, names: &[&str], value: &Json) -> Result<Action> {
    let Some(text) = value.as_str() else {
        bail!("value.toLowerCase is not a function");
    };
    let lower = json!(text.to_lowercase());
    validate_value(&lower, names)?;
    let index = names.iter().position(|n| lower == *n).unwrap_or_default();
    send_enum(dp, u8::try_from(index)?)
}

/// `value` within `min..=max` (JavaScript comparisons), else `error`.
fn within(value: &Json, min: f64, max: f64, error: &str) -> Result<f64> {
    let n = js::number(value);
    if n >= min && n <= max {
        Ok(n)
    } else {
        bail!("{error}")
    }
}

/// `Math.round(value * 10)`
fn tenths_of(n: f64) -> Json {
    number_json(js::math_round(n * 10.0))
}

/// The 8 `"HH:MM/T"` periods of the schedule's text.
fn schedule_payload(value: &Json) -> Result<Vec<u8>> {
    let Some(text) = value.as_str() else {
        bail!("value.split is not a function");
    };
    let periods: Vec<&str> = text.split(' ').collect();
    let mut payload = Vec::with_capacity(PERIODS * 4);
    for i in 0..PERIODS {
        let Some(period) = periods.get(i) else {
            bail!("Cannot read properties of undefined (reading 'split')");
        };
        let mut parts = period.split('/');
        let mut hm = parts.next().unwrap_or_default().split(':');
        let int = |s: Option<&str>| s.map_or(f64::NAN, |s| js::parse_int(&json!(s)));
        let (h, m) = (int(hm.next()), int(hm.next()));
        let temp = parts
            .next()
            .map_or(f64::NAN, |s| js::parse_float(&json!(s)));
        #[expect(
            clippy::manual_range_contains,
            reason = "NaN passes the comparisons, as in herdsman"
        )]
        if h < 0.0 || h >= 24.0 || m < 0.0 || m >= 60.0 || temp < 5.0 || temp > 60.0 {
            bail!("Invalid hour, minute or temperature of: {period}");
        }
        // `convertDecimalValueTo2ByteHexArray`
        let raw = js::to_uint32(js::math_round(temp * 10.0));
        let [_, _, hi, lo] = raw.to_be_bytes();
        payload.extend([byte(&json!(h)), byte(&json!(m)), hi, lo]);
    }
    Ok(payload)
}

/// `upper_temp`: the ceiling, then the stored setpoint again (20 °C without one).
fn upper_temp(value: &Json, set: &SetMeta) -> Result<Vec<Action>> {
    within(value, 35.0, 95.0, "Supported values are in range [35, 95]")?;
    let setpoint = stored(&set.meta, set.endpoint_id(), |s| s.setpoint).unwrap_or(20.0);
    Ok(vec![
        send_value(dp::SET_TEMP_CEILING, &number_json(js::number(value)))?,
        Action::Wait { ms: PAUSE_MS },
        send_value(dp::SET_TEMP, &tenths_of(setpoint))?,
    ])
}

/// One key of `legacy.toZigbee.x5h_thermostat`.
fn set(key: &str, value: &Json, set: &SetMeta) -> Result<Vec<Action>> {
    let is = |s: &str| value.as_str() == Some(s);
    let action = match key {
        "system_mode" => send_bool(dp::STATE, is("heat"))?,
        "preset" => send_named(dp::MODE, &PRESETS, value)?,
        "upper_temp" => return upper_temp(value, set),
        "deadzone_temperature" => {
            let n = within(value, 0.5, 9.5, "Supported values are in range [0.5, 9.5]")?;
            send_value(dp::TEMP_DIFF, &tenths_of(n))?
        }
        "heating_temp_limit" => {
            let n = within(value, 5.0, 60.0, "Supported values are in range [5, 60]")?;
            send_value(dp::PROTECTION_TEMP_LIMIT, &number_json(n))?
        }
        "local_temperature_calibration" => {
            let n = within(
                value,
                -9.9,
                9.9,
                "Supported values are in range [-9.9, 9.9]",
            )?;
            send_value(
                dp::TEMP_CORRECTION,
                &number_json(unsigned(js::math_round(n * 10.0))),
            )?
        }
        "factory_reset" => send_bool(dp::FACTORY_RESET, is("ON"))?,
        "week" => send_enum(dp::WORKING_DAY_SETTING, week_key(value))?,
        "frost_protection" => send_bool(dp::FROST_PROTECTION, is("ON"))?,
        "sound" => send_bool(dp::SOUND, is("ON"))?,
        "brightness_state" => send_named(dp::BACKPLANE_BRIGHTNESS, &BRIGHTNESS, value)?,
        "sensor" => send_named(dp::SENSOR_SELECTION, &SENSORS, value)?,
        "current_heating_setpoint" => {
            let error = format!("Unsupported value: {}", js::string(value));
            let n = within(value, 5.0, 60.0, &error)?;
            send_value(dp::SET_TEMP, &tenths_of(n))?
        }
        "child_lock" => send_bool(dp::CHILD_LOCK, is("LOCK"))?,
        "schedule" => send_raw(dp::WEEKLY_PROCEDURE, &schedule_payload(value)?)?,
        _ => return Ok(vec![]),
    };
    Ok(vec![action])
}

/// `legacy.toZigbee.x5h_thermostat`
pub fn tz_x5h_thermostat() -> ToZigbee {
    ToZigbee::new([
        "system_mode",
        "current_heating_setpoint",
        "sensor",
        "brightness_state",
        "sound",
        "frost_protection",
        "week",
        "factory_reset",
        "local_temperature_calibration",
        "heating_temp_limit",
        "deadzone_temperature",
        "upper_temp",
        "preset",
        "child_lock",
        "schedule",
    ])
    .on_set(|key, value, meta| actions(set(key, value, meta)?))
}
