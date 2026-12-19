//! herdsman's legacy Tuya datapoint converters (lib/legacy.ts): covers, switches, sensors,
//! dimmers and lights.

mod cover;
mod data_point_test;
mod light;
mod sensors;
mod switch;
pub(super) mod thermostat;
mod zb003x;

pub use cover::{
    fz_legacy_cover, is_cover_inverted, legacy_cover, state_enums as cover_state_enums,
    tz_legacy_cover_control, tz_legacy_cover_options,
};
pub use data_point_test::tz_data_point_test;
pub use light::{
    fz_tuya_dimmer, fz_tuya_light_wz5, fz_zb006x_settings, tz_tuya_dimmer_level,
    tz_tuya_dimmer_state, tz_tuya_light_wz5, tz_zb006x_settings,
};
pub use sensors::{
    fz_air_quality, fz_dinrail_switch, fz_nous_lcd_sensor, fz_ts0222, fz_water_leak,
    tz_nous_lcd_sensor,
};
pub use switch::{fz_legacy_switch, fz_moes_switch, tz_legacy_switch_state, tz_moes_switch};
pub use zb003x::{fz_zb003x, fz_zb003x_attr, fz_zb003x_occupancy, tz_zb003x};

use anyhow::Result;
use serde_json::Value as Json;

use super::datapoints::{SendCommand, data_value, send_bytes};
use super::dp_type;
use crate::{Action, ZclMessage};
use protocol::js;
use protocol::zcl::specific::TuyaDatapointValue;

/// `msg.data.dpValues`
fn dp_values(msg: &ZclMessage) -> impl Iterator<Item = &Json> {
    msg.data
        .get("dpValues")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
}

fn dp_of(dp_value: &Json) -> Option<u8> {
    dp_value["dp"].as_u64().and_then(|d| u8::try_from(d).ok())
}

/// `firstDpValue`: most legacy converters only look at the first datapoint of a message.
fn first_dp_value(msg: &ZclMessage) -> Option<(u8, Json)> {
    let dp_value = dp_values(msg).next()?;
    Some((dp_of(dp_value)?, data_value(dp_value)))
}

/// legacy.ts `convertDecimalValueTo4ByteHexArray`: `Number(value).toString(16)` padded to 8
/// characters and cut into four, each read with `parseInt(.., 16)`. Unlike tuya.ts it doesn't
/// round, and the text of a negative number or a fraction gives other bytes than its value
/// (-25 is "00000-19": `[0, 0, 0, 25]`).
fn value_bytes(value: &Json) -> [u8; 4] {
    let hex = format!("{:0>8}", js::to_string_radix(js::number(value), 16));
    let chunk = |range: std::ops::Range<usize>| {
        let text = hex.get(range).unwrap_or_default();
        // `Buffer.from([..])`: NaN is 0, the rest modulo 256
        let byte = js::parse_int_radix(text, 16);
        js::to_uint32(if byte.is_nan() { 0.0 } else { byte }).to_le_bytes()[0]
    };
    [chunk(0..2), chunk(2..4), chunk(4..6), chunk(6..hex.len())]
}

/// legacy.ts `dpValueFromIntValue(dp, value)`
fn dp_value_int(dp: u8, value: &Json) -> TuyaDatapointValue {
    TuyaDatapointValue {
        dp,
        datatype: dp_type::VALUE,
        data: value_bytes(value).to_vec(),
    }
}

/// legacy.ts `sendDataPoint*(entity, dp, value)`, as `dataRequest`
fn send_datapoint(dp: u8, datatype: u8, value: &Json) -> Result<Action> {
    send_legacy_datapoint(dp, datatype, value, SendCommand::DataRequest, None)
}

/// legacy.ts `sendDataPoint*(entity, dp, value, cmd, seq)`: tuya.ts's, but a value datapoint
/// is encoded as legacy.ts does.
pub fn send_legacy_datapoint(
    dp: u8,
    datatype: u8,
    value: &Json,
    cmd: SendCommand,
    seq: Option<u16>,
) -> Result<Action> {
    if datatype == dp_type::VALUE {
        return Ok(send_bytes(dp, datatype, &value_bytes(value), cmd, seq));
    }
    super::datapoints::send_datapoint_with(dp, datatype, value, cmd, seq)
}
