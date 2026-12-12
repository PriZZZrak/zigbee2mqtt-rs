//! `legacy.toZigbee.tuya_data_point_test`: sends any datapoint, for finding out what a Tuya
//! device's datapoints do (`{"tuya_data_point_test": "<type>,<dp>,<data>"}`).

use anyhow::{Result, bail};
use serde_json::{Value as Json, json};

use super::super::datapoints::send_datapoint;
use super::super::dp_type;
use crate::utils::assert_string;
use crate::{Payload, SetResult, ToZigbee};
use protocol::js;

/// `Number.parseInt(text, 10)`, a byte as `Buffer.from([..])` stores it (NaN is 0).
fn byte(text: Option<&str>) -> u8 {
    let n = text.map_or(f64::NAN, |t| js::parse_int(&json!(t)));
    js::to_uint32(n).to_le_bytes()[0]
}

/// The datapoint of `"<type>,<dp>,<data>"`: `raw` / `bitmap` take bytes (`raw,101,1,2,3`),
/// `bool` `1` or anything else, `value` and `enum` a number. An unknown type sends nothing.
fn data_point(text: &str) -> Result<Option<(u8, u8, Json)>> {
    let args: Vec<&str> = text.split(',').collect();
    let dp = byte(args.get(1).copied());
    let bytes = || {
        json!(
            args.iter()
                .skip(2)
                .map(|a| byte(Some(a)))
                .collect::<Vec<_>>()
        )
    };
    let int = || args.get(2).map_or(f64::NAN, |a| js::parse_int(&json!(a)));
    Ok(Some(match args[0] {
        "raw" => (dp, dp_type::RAW, bytes()),
        "bitmap" => (dp, dp_type::BITMAP, bytes()),
        "bool" => (dp, dp_type::BOOL, json!(args.get(2) == Some(&"1"))),
        "value" => {
            let n = int();
            if n.is_nan() {
                bail!("tuya_data_point_test: '{text}' has no number for the value");
            }
            (dp, dp_type::VALUE, json!(n))
        }
        "enum" => (dp, dp_type::ENUM, json!(byte(args.get(2).copied()))),
        _ => return Ok(None),
    }))
}

/// `legacy.toZigbee.tuya_data_point_test`
pub fn tz_data_point_test() -> ToZigbee {
    ToZigbee::new(["tuya_data_point_test"]).on_set(|_, value, _| {
        let text = assert_string(value, None)?;
        let actions = data_point(text)?
            .map(|(dp, datatype, data)| send_datapoint(dp, datatype, &data))
            .transpose()?
            .into_iter()
            .collect();
        Ok(SetResult {
            actions,
            state: Payload::new(),
        })
    })
}
