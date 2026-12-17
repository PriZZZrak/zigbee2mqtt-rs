//! herdsman-converters' `philips_hue_factory_reset` action: Hue bulbs reset by their serial
//! numbers through Touchlink ([`zigbee::Zigbee::touchlink_hue_reset`]).

use serde::Deserialize;
use serde_json::Value as Json;

use super::super::Result;
use super::super::payload::parse;
use crate::Bridge;
use crate::error::ApiError;
use protocol::js;

/// Resets the bulbs `params` names, telling them to join the extended PAN ID it gives, else
/// the network's.
pub(super) async fn factory_reset(b: &Bridge, params: &Json) -> Result<()> {
    let params: HueResetParams = parse(params).unwrap_or_default();
    let zigbee = b.app.zigbee();
    let (extended_pan_id, serials) = params.parse(&zigbee.network().extended_pan_id)?;
    zigbee
        .touchlink_hue_reset(extended_pan_id, &serials)
        .await?;
    Ok(())
}

/// herdsman-converters `ACTIONS.philips_hue_factory_reset` parameters, read as JavaScript does.
#[derive(Deserialize, Default)]
struct HueResetParams {
    /// `0x` and 16 hex digits; none (or any falsy value): the network's
    #[serde(default)]
    extended_pan_id: Json,
    /// the 6 hex digits printed on each bulb
    #[serde(default)]
    serial_numbers: Json,
}

impl HueResetParams {
    /// herdsman-converters' asserts, in their order; `network` is the network's extended PAN
    /// ID (`0x` and 16 hex digits).
    fn parse(&self, network: &str) -> Result<(u64, Vec<u32>)> {
        let extended_pan_id = if js::truthy(&self.extended_pan_id) {
            self.extended_pan_id.as_str()
        } else {
            Some(network)
        };
        let extended_pan_id = extended_pan_id
            .and_then(|id| hex_digits(id.strip_prefix("0x")?, 16))
            .ok_or(ApiError::HueResetExtendedPanId)?;
        let serials = (self.serial_numbers.as_array())
            .filter(|serials| !serials.is_empty())
            .and_then(|serials| {
                let serial = |s: &Json| u32::try_from(hex_digits(s.as_str()?, 6)?).ok();
                serials.iter().map(serial).collect::<Option<Vec<_>>>()
            })
            .ok_or(ApiError::HueResetSerialNumbers)?;
        Ok((extended_pan_id, serials))
    }
}

/// `/^[a-f0-9]{len}$/i`, as a number.
fn hex_digits(text: &str, len: usize) -> Option<u64> {
    let hex = text.len() == len && text.bytes().all(|b| b.is_ascii_hexdigit());
    hex.then(|| u64::from_str_radix(text, 16).ok()).flatten()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn hue_reset_params_like_herdsman_converters() {
        let network = "0xdddddddddddddddd";
        let parse = |p: Json| {
            let params: HueResetParams = parse(&p).unwrap_or_default();
            params.parse(network)
        };
        let ok = parse(json!({"serial_numbers": ["12345A", "abcdef"]})).unwrap();
        assert_eq!(ok, (0xdddd_dddd_dddd_dddd, vec![0x0012_345a, 0x00ab_cdef]));
        let given = json!({"extended_pan_id": "0x00000000000000AB", "serial_numbers": ["000001"]});
        assert_eq!(parse(given).unwrap(), (0xab, vec![1]));
        // a falsy extended PAN ID is the network's
        let falsy = json!({"extended_pan_id": "", "serial_numbers": ["000001"]});
        assert_eq!(parse(falsy).unwrap().0, 0xdddd_dddd_dddd_dddd);

        for bad in [
            json!({"extended_pan_id": "0xdd", "serial_numbers": ["000001"]}),
            json!({"extended_pan_id": 5, "serial_numbers": ["000001"]}),
            json!({"extended_pan_id": "dddddddddddddddd", "serial_numbers": ["000001"]}),
        ] {
            assert!(matches!(parse(bad), Err(ApiError::HueResetExtendedPanId)));
        }
        for bad in [
            json!({}),
            json!({"serial_numbers": []}),
            json!({"serial_numbers": ["12345"]}),
            json!({"serial_numbers": ["12345g"]}),
            json!({"serial_numbers": [123456]}),
            json!({"serial_numbers": "123456"}),
            json!("123456"),
        ] {
            assert!(
                matches!(parse(bad.clone()), Err(ApiError::HueResetSerialNumbers)),
                "{bad}"
            );
        }
    }
}
