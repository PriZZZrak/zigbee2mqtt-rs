//! Requests shared by the Lumi converters (`manufacturerOptions.lumi`).

use serde_json::{Value as Json, json};

use super::MANUFACTURER_CODE;
use crate::{Action, DeviceField, ZclAction, ZclOptions};
use protocol::zcl::dt;

/// A request with `manufacturerOptions.lumi` (the Lumi manufacturer code).
pub(super) fn lumi(action: ZclAction) -> Action {
    Action::Zcl(action.manufacturer(MANUFACTURER_CODE))
}

/// `{...manufacturerOptions.lumi, timeout: 35000}`: for a device that wakes up every 30 s.
pub(super) fn lumi_sleepy(action: ZclAction) -> Action {
    Action::WithOptions {
        options: ZclOptions {
            timeout_ms: Some(35_000),
            ..ZclOptions::default()
        },
        action: Box::new(action.manufacturer(MANUFACTURER_CODE)),
    }
}

/// `entity.write(cluster, {id: {value, type}}, manufacturerOptions.lumi)`
pub(super) fn lumi_write_to(cluster: &str, attribute: u16, data_type: u8, value: Json) -> Action {
    lumi(ZclAction::write(
        cluster,
        vec![(attribute.to_string(), Some(data_type), value)],
    ))
}

/// `entity.write("manuSpecificLumi", {attr: {value, type}}, manufacturerOptions.lumi)`
pub(crate) fn lumi_write(attribute: u16, data_type: u8, value: Json) -> Action {
    lumi_write_to("manuSpecificLumi", attribute, data_type, value)
}

/// `entity.read("manuSpecificLumi", [attr], manufacturerOptions.lumi)`
pub(crate) fn lumi_read(attribute: u16) -> Action {
    lumi(ZclAction::read(
        "manuSpecificLumi",
        vec![attribute.to_string()],
    ))
}

/// IEEE address of the virtual sensor whose values a W100 or W600 uses as its external sensor's
/// (`w100FictiveSensor`, `W600_EXTERNAL_TEMP_SENSOR`).
pub(super) const FICTIVE_SENSOR: [u8; 8] = [0x00, 0x15, 0x8d, 0x00, 0x01, 0x9d, 0x1b, 0x98];

/// `device.meta[key] = value; device.save()`
pub(super) fn set_meta(key: &str, value: Json) -> Action {
    Action::set_device_field(DeviceField::Meta(key.into()), value)
}

/// `w100WriteFrame` / `buildW600SensorPayload`: a frame in attribute 0xFFF2.
pub(super) fn write_frame(kind: u8, counter: u8, action: u8, payload: &[u8]) -> Action {
    let length = u8::try_from(payload.len()).expect("the frames are short");
    let header = [0xaa, 0x71, length + 3, kind, counter];
    let checksum = header.iter().fold(0_u8, |sum, b| sum.wrapping_sub(*b));
    let mut value = header.to_vec();
    value.extend([checksum, action, 0x41, length]);
    value.extend(payload);
    let attributes = vec![("65522".into(), Some(dt::OCTET_STR), json!(value))];
    lumi(ZclAction::write("manuSpecificLumi", attributes).disable_default_response(true))
}
