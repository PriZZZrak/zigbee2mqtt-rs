//! herdsman's legacy converters of the Fantem ZB003-X 4 in 1 sensor (lib/legacy.ts `ZB003X`,
//! `ZB003X_attr`, `ZB003X_occupancy`), which Immax 07502L shares: Tuya datapoints for the
//! measurements and settings, IAS zone attributes for the PIR sensitivity and keep time.

use std::sync::Arc;

use anyhow::{Result, bail};
use serde_json::{Value as Json, json};

use super::super::datapoints::SendCommand;
use super::super::{CLUSTER, dp_type};
use super::{first_dp_value, send_legacy_datapoint};
use crate::converters::{fz, num};
use crate::number::number_json;
use crate::{
    Action, FromZigbee, Payload, PayloadExt, REPORT, SetResult, ToZigbee, ZclAction, ZclMessage,
    command_types,
};
use protocol::js;
use protocol::zcl::dt;

const REPORTING_TIME: u8 = 102;
const TEMP_CALIBRATION: u8 = 104;
const HUMIDITY_CALIBRATION: u8 = 105;
const LUX_CALIBRATION: u8 = 106;
const TEMPERATURE: u8 = 107;
const HUMIDITY: u8 = 108;
const MOTION_ENABLE: u8 = 109;
const BATTERY: u8 = 110;
const LED_ENABLE: u8 = 111;
const REPORTING_ENABLE: u8 = 112;

const IAS_ZONE: &str = "ssIasZone";
/// The PIR keep time, a manufacturer attribute of `ssIasZone`.
const KEEP_TIME_ATTRIBUTE: &str = "61441";
const SENSITIVITIES: [&str; 3] = ["low", "medium", "high"];
const KEEP_TIMES: [u16; 6] = [0, 30, 60, 120, 240, 480];

/// `value > 0x7fffffff ? 0xffffffff - value : value`: a calibration sent as two's complement,
/// read back one off (-1 is 0).
fn calibration(value: &Json) -> f64 {
    let v = js::number(value);
    if v > f64::from(0x7fff_ffff_u32) {
        f64::from(u32::MAX) - v
    } else {
        v
    }
}

/// `legacy.fromZigbee.ZB003X`: the first datapoint of a message.
fn datapoints(msg: &ZclMessage) -> Option<Payload> {
    let (dp, value) = first_dp_value(msg)?;
    let (key, value) = match dp {
        TEMPERATURE => ("temperature", number_json(js::number(&value) / 10.0)),
        HUMIDITY => ("humidity", value),
        // the second battery, the first is fz.battery's
        BATTERY => ("battery2", value),
        REPORTING_TIME => ("reporting_time", value),
        // `(..).toFixed(1)`: a string
        TEMP_CALIBRATION => (
            "temperature_calibration",
            json!(js::to_fixed(calibration(&value) / 10.0, 1)),
        ),
        HUMIDITY_CALIBRATION => ("humidity_calibration", number_json(calibration(&value))),
        LUX_CALIBRATION => ("illuminance_calibration", number_json(calibration(&value))),
        MOTION_ENABLE => ("pir_enable", value),
        LED_ENABLE => ("led_enable", json!(!js::truthy(&value))),
        REPORTING_ENABLE => ("reporting_enable", value),
        _ => {
            tracing::debug!("Unrecognized DP #{dp}: {value}");
            return None;
        }
    };
    Some(Payload::from_iter([(key.into(), value)]))
}

/// `lookup[value]` of a lookup keyed 0, 1, ..: `None` (undefined) for another value.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a whole number below the table's length"
)]
fn lookup<T: Copy>(table: &[T], value: Option<f64>) -> Option<T> {
    let v = value.filter(|v| v.fract() == 0.0 && *v >= 0.0 && *v < 256.0)?;
    table.get(v as usize).copied()
}

/// `legacy.fromZigbee.ZB003X_attr`: the PIR sensitivity, else its keep time. The key of an
/// undefined value is left out.
fn zone_attributes(msg: &ZclMessage) -> Option<Payload> {
    let data = &msg.data;
    let mut result = Payload::new();
    if data.contains_key("currentZoneSensitivityLevel") {
        let value = num(data, "currentZoneSensitivityLevel");
        if let Some(name) = lookup(&SENSITIVITIES, value) {
            result.set("sensitivity", name);
        }
    } else if data.contains_key(KEEP_TIME_ATTRIBUTE) {
        if let Some(secs) = lookup(&KEEP_TIMES, num(data, KEEP_TIME_ATTRIBUTE)) {
            result.set("keep_time", secs);
        }
    } else {
        return None;
    }
    Some(result)
}

/// `legacy.fromZigbee.ZB003X_occupancy`: zone status bit 0 is the motion, bit 2 the tamper.
fn occupancy(msg: &ZclMessage) -> Payload {
    let status = js::to_int32(num(&msg.data, "zonestatus").unwrap_or(f64::NAN));
    let mut result = Payload::new();
    result.set("occupancy", status & 1 > 0);
    result.set("tamper", status & 4 > 0);
    result
}

/// `if (value < 0) value = 0xffffffff + value + 1`
fn unsigned(v: f64) -> Json {
    number_json(if v < 0.0 {
        f64::from(u32::MAX) + v + 1.0
    } else {
        v
    })
}

fn send(dp: u8, datatype: u8, value: &Json) -> Result<Action> {
    send_legacy_datapoint(dp, datatype, value, SendCommand::SendData, None)
}

/// A write of the IAS zone cluster.
fn write_zone(attribute: &str, data_type: Option<u8>, value: Json) -> Action {
    Action::Zcl(ZclAction::write(
        IAS_ZONE,
        vec![(attribute.into(), data_type, value)],
    ))
}

/// `legacy.toZigbee.ZB003X`: the settings, sent with `sendData`.
fn set(key: &str, value: &Json) -> Result<Action> {
    let number = || js::number(value);
    Ok(match key {
        "reporting_time" => send(REPORTING_TIME, dp_type::VALUE, value)?,
        "temperature_calibration" => send(
            TEMP_CALIBRATION,
            dp_type::VALUE,
            &unsigned(js::math_round(number() * 10.0)),
        )?,
        "humidity_calibration" => send(HUMIDITY_CALIBRATION, dp_type::VALUE, &unsigned(number()))?,
        "illuminance_calibration" => send(LUX_CALIBRATION, dp_type::VALUE, &unsigned(number()))?,
        "pir_enable" => send(MOTION_ENABLE, dp_type::BOOL, value)?,
        "led_enable" => send(LED_ENABLE, dp_type::BOOL, &json!(*value == json!(false)))?,
        "reporting_enable" => send(REPORTING_ENABLE, dp_type::BOOL, value)?,
        // an undefined level is written as 0, as Node writes NaN
        "sensitivity" => {
            let level = SENSITIVITIES.iter().position(|s| value.as_str() == Some(s));
            write_zone(
                "currentZoneSensitivityLevel",
                None,
                json!(level.unwrap_or(0)),
            )
        }
        "keep_time" => {
            let text = js::string(value);
            let index = KEEP_TIMES.iter().position(|t| t.to_string() == text);
            write_zone(
                KEEP_TIME_ATTRIBUTE,
                Some(dt::UINT8),
                json!(index.unwrap_or(0)),
            )
        }
        _ => bail!("tz.ZB003X: Unhandled key {key}"),
    })
}

/// `legacy.fromZigbee.ZB003X`
pub fn fz_zb003x() -> FromZigbee {
    let types = command_types(["activeStatusReport"]);
    fz(CLUSTER, types, vec![], Arc::new(|msg, _| datapoints(msg)))
}

/// `legacy.fromZigbee.ZB003X_attr`
pub fn fz_zb003x_attr() -> FromZigbee {
    fz(
        IAS_ZONE,
        REPORT,
        vec![],
        Arc::new(|msg, _| zone_attributes(msg)),
    )
}

/// `legacy.fromZigbee.ZB003X_occupancy`
pub fn fz_zb003x_occupancy() -> FromZigbee {
    let types = command_types(["statusChangeNotification"]);
    fz(
        IAS_ZONE,
        types,
        vec![],
        Arc::new(|msg, _| Some(occupancy(msg))),
    )
}

/// `legacy.toZigbee.ZB003X` (publishes no state)
pub fn tz_zb003x() -> ToZigbee {
    ToZigbee::new([
        "reporting_time",
        "temperature_calibration",
        "humidity_calibration",
        "illuminance_calibration",
        "pir_enable",
        "led_enable",
        "reporting_enable",
        "sensitivity",
        "keep_time",
    ])
    .on_set(|key, value, _| {
        Ok(SetResult {
            actions: vec![set(key, value)?],
            state: Payload::new(),
        })
    })
}
