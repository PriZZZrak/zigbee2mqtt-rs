//! What `numericAttributes2Payload` does besides the payload, as requests for the responder of
//! `lumi_specific`: herdsman does it inside the converter.

use serde_json::{Map, Value as Json};

use super::{FIRMWARE_13, numeric_attributes_lookup};
use crate::vendors::lumi::cube;
use crate::vendors::lumi::curtain::terminal;
use crate::{Action, DeviceField, Meta, ZclAction, ZclMessage};

/// The requests that follow a message whose payload the converter already produced.
pub(in crate::vendors::lumi) fn effects(msg: &ZclMessage, meta: &Meta) -> Vec<Action> {
    let mut actions = vec![];
    // ZNCLBL01LM: after the motor stops, its position (107 can still be stale near the end);
    // a failure is only logged
    if terminal::take_read_position(meta, msg.endpoint) {
        let read = ZclAction::read("closuresWindowCovering", ["currentPositionLiftPercentage"])
            .endpoint(msg.endpoint);
        actions.push(Action::Optional(Box::new(Action::Zcl(read))));
    }
    if meta.model == "CTP-R01" && msg.data.contains_key("247") {
        actions.extend(cube::switch(meta));
    }
    if let Ok(data) = numeric_attributes_lookup(&msg.data) {
        actions.extend(firmware(meta, &data));
    }
    actions
}

/// Keys 13 / 238 are the real firmware version of some models: it replaces the one `genBasic`
/// and `genOta` advertise (zigbee2mqtt#15745).
fn firmware(meta: &Meta, data: &Map<String, Json>) -> Vec<Action> {
    let key_238 = meta.model == "ZNCLBL01LM" && data.contains_key("238");
    let key = if key_238 {
        "238"
    } else if FIRMWARE_13.contains(&meta.model) {
        "13"
    } else {
        return vec![];
    };
    let Some(value) = data.get(key) else {
        return vec![];
    };
    let Some(version) = value.as_f64().and_then(decode_firmware_version) else {
        return vec![];
    };
    vec![
        Action::set_device_field(DeviceField::Meta("lumiFileVersion".into()), value.clone()),
        Action::set_device_field(DeviceField::SwBuildId, version),
    ]
}

/// `trv.decodeFirmwareVersionString`: the integer's little endian bytes, from the most
/// significant one and without it, written one after another as decimal numbers, read as a
/// number and padded to four digits (`[25, 8, 0, 0]` is `0.0.0_0825`). `None` where
/// `writeUInt32LE` throws.
pub(in crate::vendors::lumi) fn decode_firmware_version(value: f64) -> Option<String> {
    if value.fract() != 0.0 || !(0.0..=f64::from(u32::MAX)).contains(&value) {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "an integer within u32, checked above"
    )]
    let bytes = (value as u32).to_be_bytes();
    let digits: String = bytes[1..].iter().map(u8::to_string).collect();
    let number: u64 = digits.parse().ok()?;
    Some(format!("0.0.0_{number:0>4}"))
}

#[cfg(test)]
mod tests {
    use super::decode_firmware_version;

    /// herdsman's comment: `[25, 8, 0, 0]` is 0.0.0_0825; a number is not padded beyond four
    /// digits; a fraction throws in `writeUInt32LE`
    #[test]
    fn firmware_version_like_herdsman() {
        assert_eq!(
            decode_firmware_version(f64::from(0x0000_0819)).as_deref(),
            Some("0.0.0_0825")
        );
        assert_eq!(
            decode_firmware_version(f64::from(0x0001_1619)).as_deref(),
            Some("0.0.0_12225")
        );
        assert_eq!(decode_firmware_version(1.5), None);
    }
}
