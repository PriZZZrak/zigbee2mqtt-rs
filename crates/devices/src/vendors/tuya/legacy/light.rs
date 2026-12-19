//! herdsman's legacy Tuya datapoint dimmers and lights (lib/legacy.ts): `tuya_dimmer` /
//! `tuya_dimmer_state` / `tuya_dimmer_level`, the Skydance WZ5 controllers' `tuya_light_wz5`
//! and the Fantem ZB006-X's `ZB006X_settings`.

use std::sync::Arc;

use anyhow::{Result, bail};
use serde_json::{Value as Json, json};

use super::super::datapoints::{SendCommand, data_value, dp_value_enum, send_datapoints};
use super::super::{CLUSTER, dp_type};
use super::{dp_of, dp_value_int, dp_values, first_dp_value, send_legacy_datapoint};
use crate::converters::fz;
use crate::light::{clamp_color_temp, map_number_range};
use crate::number::number_json;
use crate::{
    FromZigbee, Meta, Payload, PayloadExt, SetMeta, SetResult, ToZigbee, ZclMessage, command_types,
};
use protocol::js;
use protocol::types::OnOff;
use protocol::zcl::specific::TuyaDatapointValue;

/// `dataPoints.state`
const STATE: u8 = 1;
/// `dataPoints.eardaDimmerLevel` (also `silvercrestChangeMode`)
const EARDA_LEVEL: u8 = 2;
/// `dataPoints.dimmerLevel` = `dimmerMinLevel` (also `silvercrestSetBrightness`)
const DIMMER_LEVEL: u8 = 3;
/// `dataPoints.dimmerMaxLevel` (also `silvercrestSetColor`)
const DIMMER_MAX_LEVEL: u8 = 5;
/// `dataPoints.silvercrestChangeMode`
const CHANGE_MODE: u8 = 2;
/// `dataPoints.silvercrestSetColorTemp`
const SET_COLOR_TEMP: u8 = 4;
/// `dataPoints.silvercrestSetColor`
const SET_COLOR: u8 = 5;
/// `silvercrestModes.white` / `.color`
const MODE_WHITE: u8 = 0;
const MODE_COLOR: u8 = 1;
/// The color temperature range of `tuya_light_wz5`.
const WZ5_COLOR_TEMP: (f64, f64) = (250.0, 454.0);

/// The dimmers whose level is datapoint 2, with minimum and maximum levels.
const EARDA: [&str; 4] = [
    "_TZE200_3p5ydos3",
    "_TZE200_9i9dt8is",
    "_TZE200_dfxkcots",
    "_TZE200_w4cryh2i",
];

/// `utils.mapNumberRange(value, ..)` with herdsman's default precision 0.
fn map(value: f64, from: (f64, f64), to: (f64, f64)) -> f64 {
    map_number_range(value, from.0, from.1, to.0, to.1, 0)
}

fn mapped(value: &Json, from: (f64, f64), to: (f64, f64)) -> Json {
    number_json(map(js::number(value), from, to))
}

fn manufacturer<'a>(meta: &Meta<'a>) -> &'a str {
    meta.device.manuf_name.as_deref().unwrap_or_default()
}

/// `legacy.fromZigbee.tuya_dimmer`
fn dimmer(msg: &ZclMessage, meta: &Meta) -> Option<Payload> {
    let dp_value = dp_values(msg).next()?;
    let dp = dp_of(dp_value)?;
    let value = data_value(dp_value);
    let mut result = Payload::new();
    if dp == STATE {
        result.set("state", OnOff::from(js::truthy(&value)));
        return Some(result);
    }
    let manufacturer = manufacturer(meta);
    let number = js::number(&value);
    if manufacturer == "_TZE200_swaamsoy" {
        if dp != EARDA_LEVEL {
            return None;
        }
        if number < 10.0 {
            tracing::debug!("tuya_dimmer: brightness {value} is out of range 10..1000");
        }
        result.set("brightness", mapped(&value, (10.0, 1000.0), (0.0, 254.0)));
    } else if EARDA.contains(&manufacturer) {
        let (key, to) = match dp {
            EARDA_LEVEL => ("brightness", (0.0, 254.0)),
            DIMMER_LEVEL => ("min_brightness", (1.0, 255.0)),
            DIMMER_MAX_LEVEL => ("max_brightness", (1.0, 255.0)),
            _ => {
                tracing::debug!("tuya_dimmer: unexpected datapoint {dp} with data {dp_value}");
                return None;
            }
        };
        result.set(key, mapped(&value, (0.0, 1000.0), to));
    } else {
        if dp != DIMMER_LEVEL {
            tracing::debug!("tuya_dimmer: unexpected datapoint {dp} with data {dp_value}");
        }
        if dp_value["datatype"].as_u64() != Some(u64::from(dp_type::VALUE)) {
            tracing::debug!("tuya_dimmer: unexpected datatype of {dp_value}");
            return None;
        }
        if number < 10.0 {
            tracing::debug!("tuya_dimmer: brightness {value} is out of range 10..1000");
        }
        result.set("brightness", mapped(&value, (10.0, 1000.0), (0.0, 254.0)));
        result.set("level", value);
    }
    Some(result)
}

/// `legacy.toZigbee.tuya_dimmer_state`: datapoint 1 with transaction 1, like the level
/// (zigbee2mqtt issue 6366).
fn set_dimmer_state(value: &Json) -> Result<SetResult> {
    let on = json!(value.as_str() == Some("ON"));
    let action =
        send_legacy_datapoint(STATE, dp_type::BOOL, &on, SendCommand::DataRequest, Some(1))?;
    Ok(SetResult {
        actions: vec![action],
        state: Payload::new(),
    })
}

/// `legacy.toZigbee.tuya_dimmer_level`: the level scaled to 0..1000, with transaction 1.
fn set_dimmer_level(key: &str, value: &Json, set: &SetMeta) -> Result<SetResult> {
    let v = js::number(value);
    let in_range = |min: f64, max: f64| v >= min && v <= max;
    let level_dp = if EARDA.contains(&manufacturer(&set.meta)) {
        EARDA_LEVEL
    } else {
        DIMMER_LEVEL
    };
    let (dp, level) = match key {
        "brightness_min" if in_range(0.0, 100.0) => {
            (DIMMER_LEVEL, map(v, (0.0, 100.0), (0.0, 1000.0)))
        }
        "brightness_min" => bail!("Dimmer brightness_min is out of range 0..100"),
        "min_brightness" if in_range(1.0, 255.0) => {
            (DIMMER_LEVEL, map(v, (1.0, 255.0), (0.0, 1000.0)))
        }
        "min_brightness" => bail!("Dimmer min_brightness is out of range 1..255"),
        "max_brightness" if in_range(1.0, 255.0) => {
            (DIMMER_MAX_LEVEL, map(v, (1.0, 255.0), (0.0, 1000.0)))
        }
        // herdsman's text names min_brightness here too
        "max_brightness" => bail!("Dimmer min_brightness is out of range 1..255"),
        "level" if in_range(0.0, 1000.0) => (level_dp, js::math_round(v)),
        "level" => bail!("Dimmer level is out of range 0..1000"),
        "brightness_percent" if in_range(0.0, 100.0) => {
            (level_dp, map(v, (0.0, 100.0), (0.0, 1000.0)))
        }
        "brightness_percent" => bail!("Dimmer brightness_percent is out of range 0..100"),
        _ if in_range(0.0, 254.0) => (level_dp, map(v, (0.0, 254.0), (0.0, 1000.0))),
        _ => bail!("Dimmer brightness is out of range 0..254"),
    };
    let action = send_legacy_datapoint(
        dp,
        dp_type::VALUE,
        &json!(level),
        SendCommand::DataRequest,
        Some(1),
    )?;
    Ok(SetResult {
        actions: vec![action],
        state: Payload::new(),
    })
}

/// `Number.parseInt(text, 16)`: the hex digits at the start, NaN without any.
fn parse_hex(text: &str) -> f64 {
    let digits: String = text
        .trim_start()
        .chars()
        .take_while(char::is_ascii_hexdigit)
        .collect();
    u64::from_str_radix(&digits, 16).map_or(f64::NAN, |v| v as f64)
}

/// `value.substring(from, to)` of a string of single byte characters.
fn substring(text: &str, from: usize, to: usize) -> &str {
    let to = to.min(text.len());
    text.get(from.min(to)..to).unwrap_or_default()
}

/// `legacy.fromZigbee.tuya_light_wz5`: every datapoint of the message.
fn light_wz5(msg: &ZclMessage, meta: &Meta) -> Payload {
    let separate_white = meta.flags.separate_white;
    let mut result = Payload::new();
    for dp_value in dp_values(msg) {
        let value = data_value(dp_value);
        match dp_of(dp_value) {
            Some(STATE) => result.set("state", OnOff::from(js::truthy(&value))),
            Some(DIMMER_LEVEL) => {
                let key = if separate_white {
                    "white_brightness"
                } else {
                    "brightness"
                };
                result.set(key, mapped(&value, (0.0, 1000.0), (0.0, 255.0)));
            }
            Some(SET_COLOR) => {
                let text = value.as_str().unwrap_or_default();
                let h = parse_hex(substring(text, 0, 4));
                let s = parse_hex(substring(text, 4, 8));
                let b = parse_hex(substring(text, 8, 12));
                result.set("color_mode", "hs");
                let saturation = number_json(map(s, (0.0, 1000.0), (0.0, 100.0)));
                result.set(
                    "color",
                    json!({"hue": number_json(h), "saturation": saturation}),
                );
                result.set(
                    "brightness",
                    number_json(map(b, (0.0, 1000.0), (0.0, 255.0))),
                );
            }
            Some(SET_COLOR_TEMP) => {
                let (min, max) = WZ5_COLOR_TEMP;
                result.set("color_temp", mapped(&value, (0.0, 1000.0), (max, min)));
            }
            _ => {}
        }
    }
    result
}

/// `v.toString(16)`: a string is itself, a number in hexadecimal.
fn to_hex_string(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        _ => number_hex(js::number(v)),
    }
}

/// `Number.prototype.toString(16)` of an integer (NaN as "NaN"; fractions are rounded, which
/// the device can't take anyway).
fn number_hex(v: f64) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    js::round_hex(v)
}

/// `make4sizedString`: zero padded to 4 characters (a longer string is kept as it is).
fn make4(v: &str) -> String {
    if v.is_empty() {
        "0000".into()
    } else {
        format!("{v:0>4}")
    }
}

/// `fillInHSB(h, s, b, meta.state)`: the hue, saturation (0..1000) and brightness (0..1000)
/// as 4 hex digits each, from the value or else the state.
fn fill_in_hsb(h: Option<&Json>, s: Option<&Json>, b: Option<&Json>, state: &Payload) -> String {
    let color = |k: &str| {
        state
            .get("color")
            .and_then(|c| c.get(k))
            .filter(|v| js::truthy(v))
    };
    let to_1000 =
        |v: &Json, max: f64| make4(&number_hex(map(js::number(v), (0.0, max), (0.0, 1000.0))));
    let hue = match (h, color("hue")) {
        // the device expects 0..359
        (Some(h), _) if js::number(h) >= 360.0 => make4(&number_hex(359.0)),
        (Some(h), _) | (None, Some(h)) => make4(&to_hex_string(h)),
        (None, None) => "0168".into(),
    };
    let saturation = s
        .or_else(|| color("saturation"))
        .map_or_else(|| "03e8".into(), |s| to_1000(s, 100.0));
    let brightness = b
        .or_else(|| state.get("brightness").filter(|v| !v.is_null()))
        .map_or_else(|| "03e8".into(), |b| to_1000(b, 255.0));
    format!("{hue}{saturation}{brightness}")
}

/// `legacy.toZigbee.tuya_light_wz5`
fn set_light_wz5(key: &str, value: &Json, set: &SetMeta) -> Result<SetResult> {
    set.not_for_groups()?;
    let separate_white = set.meta.flags.separate_white;
    let mut state = Payload::new();
    let dp_values = if key == "white_brightness" || (!separate_white && key == "brightness") {
        let v = js::number(value);
        if !(0.0..=255.0).contains(&v) {
            bail!("Dimmer brightness is out of range 0..255");
        }
        state.set(key, value.clone());
        vec![
            dp_value_enum(CHANGE_MODE, MODE_WHITE),
            dp_value_int(DIMMER_LEVEL, &json!(map(v, (0.0, 255.0), (0.0, 1000.0)))),
        ]
    } else if key == "color_temp" {
        let (min, max) = WZ5_COLOR_TEMP;
        // herdsman's preset branch (`Number.isNaN(value)` of a string) is never taken
        let v = clamp_color_temp(js::number(value), (Some(min), Some(max)));
        state.set("color_temp", number_json(v));
        vec![
            dp_value_enum(CHANGE_MODE, MODE_WHITE),
            dp_value_int(SET_COLOR_TEMP, &json!(map(v, (max, min), (0.0, 1000.0)))),
        ]
    } else if key == "color" || (separate_white && key == "brightness") {
        if key == "brightness" {
            state.set("brightness", value.clone());
        } else {
            state.set("color", value.clone());
            state.set("color_mode", "hs");
        }
        let field = |a: &str, b: &str| {
            [a, b]
                .into_iter()
                .find_map(|k| value.get(k).filter(|v| js::truthy(v)))
        };
        // `value.b || value.brightness || key === "brightness" ? value : null`
        let b = (field("b", "brightness").is_some() || key == "brightness").then_some(value);
        let hsb = fill_in_hsb(
            field("h", "hue"),
            field("s", "saturation"),
            b,
            set.meta.state,
        );
        vec![
            dp_value_enum(CHANGE_MODE, MODE_COLOR),
            // `convertStringToHexArray`: the character codes
            TuyaDatapointValue {
                dp: SET_COLOR,
                datatype: dp_type::STRING,
                data: hsb.bytes().collect(),
            },
        ]
    } else {
        return Ok(SetResult::default());
    };
    Ok(SetResult {
        actions: vec![send_datapoints(dp_values, SendCommand::DataRequest)],
        state,
    })
}

/// `dataPoints.fantem*` of the ZB006-X
const POWER_SUPPLY_MODE: u8 = 101;
const EXT_SWITCH_TYPE: u8 = 103;
const LOAD_DETECTION_MODE: u8 = 105;
const EXT_SWITCH_STATUS: u8 = 106;
const CONTROL_MODE: u8 = 109;
const LOAD_TYPE: u8 = 112;
const LOAD_DIMMABLE: u8 = 113;

const POWER_SUPPLY_MODES: [&str; 3] = ["unknown", "no_neutral", "with_neutral"];
const SWITCH_TYPES: [&str; 5] = ["unknown", "toggle", "momentary", "rotary", "auto_config"];
const LOAD_DETECTION_MODES: [&str; 3] = ["none", "first_power_on", "every_power_on"];
const CONTROL_MODES: [&str; 3] = ["ext_switch", "remote", "both"];
const LOAD_TYPES: [&str; 4] = ["unknown", "resistive_capacitive", "unknown", "detecting"];
const LOAD_DIMMABLES: [&str; 3] = ["unknown", "dimmable", "not_dimmable"];

/// `legacy.fromZigbee.ZB006X_settings`
fn zb006x_settings(msg: &ZclMessage) -> Option<Payload> {
    let (dp, value) = first_dp_value(msg)?;
    let (key, names): (&str, &[&str]) = match dp {
        POWER_SUPPLY_MODE => ("power_supply_mode", &POWER_SUPPLY_MODES),
        EXT_SWITCH_TYPE => ("switch_type", &SWITCH_TYPES),
        LOAD_DETECTION_MODE => ("load_detection_mode", &LOAD_DETECTION_MODES),
        CONTROL_MODE => ("control_mode", &CONTROL_MODES),
        LOAD_TYPE => ("load_type", &LOAD_TYPES),
        LOAD_DIMMABLE => ("load_dimmable", &LOAD_DIMMABLES),
        EXT_SWITCH_STATUS => {
            return Some(Payload::from_iter([("switch_status".into(), value)]));
        }
        // 0 after each power on, meaning unknown
        111 => return None,
        _ => {
            tracing::debug!("Unrecognized DP|Value [{dp}|{value}]");
            return None;
        }
    };
    let mut result = Payload::new();
    // an unknown value is `undefined`, left out of the payload
    let name = value
        .as_u64()
        .and_then(|v| names.get(usize::try_from(v).ok()?));
    if let Some(name) = name {
        result.set(key, *name);
    }
    Some(result)
}

/// `legacy.toZigbee.ZB006X_settings`: `sendDataPointEnum(dp, lookup[value], "sendData")`.
fn set_zb006x_setting(key: &str, value: &Json) -> Result<SetResult> {
    let (dp, names): (u8, &[&str]) = match key {
        "switch_type" => (EXT_SWITCH_TYPE, &SWITCH_TYPES),
        "load_detection_mode" => (LOAD_DETECTION_MODE, &LOAD_DETECTION_MODES),
        _ => (CONTROL_MODE, &CONTROL_MODES),
    };
    // an unknown value is `undefined`, sent as enum 0 (`Buffer.from([undefined])`)
    let index = value
        .as_str()
        .and_then(|v| names.iter().position(|n| *n == v))
        .unwrap_or_default();
    let action = send_legacy_datapoint(
        dp,
        dp_type::ENUM,
        &json!(index),
        SendCommand::SendData,
        None,
    )?;
    Ok(SetResult {
        actions: vec![action],
        state: Payload::new(),
    })
}

/// `legacy.fromZigbee.tuya_dimmer`
pub fn fz_tuya_dimmer() -> FromZigbee {
    let types = command_types(["dataResponse", "dataReport"]);
    fz(CLUSTER, types, vec![], Arc::new(dimmer))
}

/// `legacy.toZigbee.tuya_dimmer_state`
pub fn tz_tuya_dimmer_state() -> ToZigbee {
    ToZigbee::new(["state"]).on_set(|_, value, _| set_dimmer_state(value))
}

/// `legacy.toZigbee.tuya_dimmer_level`
pub fn tz_tuya_dimmer_level() -> ToZigbee {
    ToZigbee::new([
        "brightness_min",
        "min_brightness",
        "max_brightness",
        "brightness",
        "brightness_percent",
        "level",
    ])
    .on_set(set_dimmer_level)
}

/// `legacy.fromZigbee.tuya_light_wz5`
pub fn fz_tuya_light_wz5() -> FromZigbee {
    let types = command_types(["dataResponse", "dataReport"]);
    fz(
        CLUSTER,
        types,
        vec![],
        Arc::new(|msg, meta| Some(light_wz5(msg, meta))),
    )
}

/// `legacy.toZigbee.tuya_light_wz5`
pub fn tz_tuya_light_wz5() -> ToZigbee {
    ToZigbee::new(["color", "color_temp", "brightness", "white_brightness"]).on_set(set_light_wz5)
}

/// `legacy.fromZigbee.ZB006X_settings`
pub fn fz_zb006x_settings() -> FromZigbee {
    let types = command_types(["activeStatusReport", "activeStatusReportAlt"]);
    fz(
        CLUSTER,
        types,
        vec![],
        Arc::new(|msg, _| zb006x_settings(msg)),
    )
}

/// `legacy.toZigbee.ZB006X_settings`
pub fn tz_zb006x_settings() -> ToZigbee {
    ToZigbee::new(["switch_type", "load_detection_mode", "control_mode"])
        .on_set(|key, value, _| set_zb006x_setting(key, value))
}
