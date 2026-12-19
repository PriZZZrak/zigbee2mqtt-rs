//! herdsman's legacy Tuya datapoint sensor converters (lib/legacy.ts): `tuya_water_leak`,
//! `TS0222`, `tuya_air_quality`, `tuya_dinrail_switch` and
//! `nous_lcd_temperature_humidity_sensor`.

use std::sync::Arc;

use anyhow::Result;
use serde_json::{Value as Json, json};

use super::super::datapoints::data_value;
use super::super::{CLUSTER, dp_type};
use super::{dp_of, dp_values, first_dp_value, send_datapoint};
use crate::converters::fz;
use crate::number::number_json;
use crate::{
    FromZigbee, Meta, Payload, PayloadExt, SetResult, ToZigbee, ZclMessage, command_types,
};
use protocol::js;
use protocol::types::OnOff;

/// `dataPoints.state`
const STATE: u8 = 1;
/// `dataPoints.waterLeak`
const WATER_LEAK: u8 = 101;

/// The air quality sensors publishing DP 22 as CO2 (else formaldehyde).
const CO2_ON_22: [&str; 4] = [
    "_TZE200_dwcarsat",
    "_TZE200_ryfmq5rl",
    "_TZE200_mja3fuja",
    "_TZE204_dwcarsat",
];
/// The air quality sensors publishing DP 2 as PM2.5 (else CO2).
const PM25_ON_2: [&str; 2] = ["_TZE200_dwcarsat", "_TZE204_dwcarsat"];

/// `{[key]: value / divisor}`
fn scaled(key: &str, value: &Json, divisor: f64) -> Payload {
    let mut result = Payload::new();
    result.set(key, number_json(js::number(value) / divisor));
    result
}

/// `legacy.fromZigbee.tuya_water_leak`: datapoint 101.
fn water_leak(msg: &ZclMessage) -> Option<Payload> {
    let (dp, value) = first_dp_value(msg)?;
    (dp == WATER_LEAK).then(|| Payload::from_iter([("water_leak".into(), value)]))
}

/// `legacy.fromZigbee.TS0222`: illuminance on datapoint 2, battery on 4, of every datapoint.
fn ts0222(msg: &ZclMessage) -> Payload {
    let mut result = Payload::new();
    for dp_value in dp_values(msg) {
        match dp_of(dp_value) {
            Some(2) => result.set("illuminance", data_value(dp_value)),
            Some(4) => result.set("battery", data_value(dp_value)),
            dp => tracing::debug!("Unrecognized DP #{dp:?} with data {dp_value}"),
        }
    }
    result
}

/// `legacy.fromZigbee.tuya_air_quality`: what datapoints 2 and 22 measure depends on the
/// manufacturer.
fn air_quality(msg: &ZclMessage, meta: &Meta) -> Option<Payload> {
    let (dp, value) = first_dp_value(msg)?;
    let manufacturer = meta.device.manuf_name.as_deref().unwrap_or_default();
    let number = js::number(&value);
    Some(match dp {
        18 => {
            let signed = if number > f64::from(0x2000) {
                number - f64::from(0xffff)
            } else {
                number
            };
            scaled("temperature", &Json::from(signed), 10.0)
        }
        19 => scaled("humidity", &value, 10.0),
        22 if CO2_ON_22.contains(&manufacturer) => scaled("co2", &value, 1.0),
        22 | 20 => scaled("formaldehyd", &value, 1.0),
        2 if PM25_ON_2.contains(&manufacturer) => {
            // values above the sensor's range (0..1000 ug/m3) are wrong
            if number > 1000.0 {
                return None;
            }
            scaled("pm25", &value, 1.0)
        }
        2 if manufacturer == "_TZE200_ryfmq5rl" => scaled("formaldehyd", &value, 100.0),
        2 if manufacturer == "_TZE200_mja3fuja" => scaled("formaldehyd", &value, 1.0),
        2 => scaled("co2", &value, 1.0),
        21 if manufacturer == "_TZE200_ryfmq5rl" => scaled("voc", &value, 10.0),
        21 => scaled("voc", &value, 1.0),
        _ => {
            tracing::debug!("Unrecognized DP #{dp} with data {value}");
            return None;
        }
    })
}

/// `legacy.fromZigbee.tuya_dinrail_switch`: state and the power meter (datapoints 17..20).
fn dinrail_switch(msg: &ZclMessage) -> Option<Payload> {
    let (dp, value) = first_dp_value(msg)?;
    Some(match dp {
        STATE => Payload::from_iter([("state".into(), OnOff::from(js::truthy(&value)).into())]),
        17 => scaled("energy", &value, 100.0),
        18 => scaled("current", &value, 1000.0),
        19 => scaled("power", &value, 10.0),
        20 => scaled("voltage", &value, 10.0),
        _ => {
            tracing::debug!("Unrecognized DP #{dp} with data {value}");
            return None;
        }
    })
}

/// `legacy.fromZigbee.tuya_water_leak`
pub fn fz_water_leak() -> FromZigbee {
    let types = command_types(["dataReport"]);
    fz(CLUSTER, types, vec![], Arc::new(|msg, _| water_leak(msg)))
}

/// `legacy.fromZigbee.TS0222`
pub fn fz_ts0222() -> FromZigbee {
    let types = command_types(["dataResponse", "dataReport"]);
    fz(CLUSTER, types, vec![], Arc::new(|msg, _| Some(ts0222(msg))))
}

/// `legacy.fromZigbee.tuya_air_quality`
pub fn fz_air_quality() -> FromZigbee {
    let types = command_types(["dataReport", "dataResponse"]);
    fz(CLUSTER, types, vec![], Arc::new(air_quality))
}

/// `legacy.fromZigbee.tuya_dinrail_switch`
pub fn fz_dinrail_switch() -> FromZigbee {
    let types = command_types(["dataReport", "dataResponse", "activeStatusReport"]);
    fz(
        CLUSTER,
        types,
        vec![],
        Arc::new(|msg, _| dinrail_switch(msg)),
    )
}

/// `{0: "lower_alarm", 1: "upper_alarm", 2: "canceled"}` of the LCD sensor's alarms.
const LCD_ALARMS: [&str; 3] = ["lower_alarm", "upper_alarm", "canceled"];
/// `{0: "celsius", 1: "fahrenheit"}`
const LCD_UNITS: [&str; 2] = ["celsius", "fahrenheit"];

/// `lookup[value]`, left out of the payload when `undefined`.
fn set_lookup(result: &mut Payload, key: &str, names: &[&str], value: &Json) {
    let name = value
        .as_u64()
        .and_then(|v| names.get(usize::try_from(v).ok()?));
    if let Some(name) = name {
        result.set(key, *name);
    }
}

/// `legacy.fromZigbee.nous_lcd_temperature_humidity_sensor`: every datapoint of the message.
fn lcd_sensor(msg: &ZclMessage) -> Payload {
    let mut result = Payload::new();
    for dp_value in dp_values(msg) {
        let value = data_value(dp_value);
        let tenth = |key: &str, result: &mut Payload| {
            result.set(key, number_json(js::number(&value) / 10.0));
        };
        match dp_of(dp_value) {
            Some(1) => tenth("temperature", &mut result),
            Some(2) => result.set("humidity", value),
            Some(4) => result.set("battery", value),
            Some(9) => set_lookup(&mut result, "temperature_unit_convert", &LCD_UNITS, &value),
            Some(10) => tenth("max_temperature", &mut result),
            Some(11) => tenth("min_temperature", &mut result),
            Some(12) => result.set("max_humidity", value),
            Some(13) => result.set("min_humidity", value),
            Some(14) => set_lookup(&mut result, "temperature_alarm", &LCD_ALARMS, &value),
            Some(15) => set_lookup(&mut result, "humidity_alarm", &LCD_ALARMS, &value),
            Some(17) => result.set("temperature_report_interval", value),
            Some(18) => result.set("humidity_report_interval", value),
            Some(19) => tenth("temperature_sensitivity", &mut result),
            Some(20) => result.set("humidity_sensitivity", value),
            dp => tracing::debug!("Unrecognized DP #{dp:?} with data {dp_value}"),
        }
    }
    result
}

/// `legacy.toZigbee.nous_lcd_temperature_humidity_sensor` (publishes no state).
fn set_lcd_sensor(key: &str, value: &Json) -> Result<SetResult> {
    // `Math.round(value * scale)`
    let rounded = |scale: f64| json!(js::math_round(js::number(value) * scale));
    let (dp, datatype, value) = match key {
        // `["celsius", "fahrenheit"].indexOf(value)`: -1 is sent as 255
        "temperature_unit_convert" => {
            let index = LCD_UNITS.iter().position(|u| value.as_str() == Some(u));
            (9, dp_type::ENUM, json!(index.unwrap_or(255)))
        }
        "min_temperature" => (11, dp_type::VALUE, rounded(10.0)),
        "max_temperature" => (10, dp_type::VALUE, rounded(10.0)),
        "temperature_sensitivity" => (19, dp_type::VALUE, rounded(10.0)),
        "humidity_sensitivity" => (20, dp_type::VALUE, value.clone()),
        "min_humidity" => (13, dp_type::VALUE, rounded(1.0)),
        "max_humidity" => (12, dp_type::VALUE, rounded(1.0)),
        "temperature_report_interval" => (17, dp_type::VALUE, value.clone()),
        "humidity_report_interval" => (18, dp_type::VALUE, value.clone()),
        _ => {
            tracing::warn!("Unhandled key {key}");
            return Ok(SetResult::default());
        }
    };
    Ok(SetResult {
        actions: vec![send_datapoint(dp, datatype, &value)?],
        state: Payload::new(),
    })
}

/// `legacy.fromZigbee.nous_lcd_temperature_humidity_sensor`
pub fn fz_nous_lcd_sensor() -> FromZigbee {
    let types = command_types(["dataResponse", "dataReport"]);
    fz(
        CLUSTER,
        types,
        vec![],
        Arc::new(|msg, _| Some(lcd_sensor(msg))),
    )
}

/// `legacy.toZigbee.nous_lcd_temperature_humidity_sensor`
pub fn tz_nous_lcd_sensor() -> ToZigbee {
    ToZigbee::new([
        "min_temperature",
        "max_temperature",
        "temperature_sensitivity",
        "temperature_unit_convert",
        "temperature_report_interval",
        "min_humidity",
        "max_humidity",
        "humidity_sensitivity",
        "humidity_report_interval",
    ])
    .on_set(|key, value, _| set_lcd_sensor(key, value))
}
