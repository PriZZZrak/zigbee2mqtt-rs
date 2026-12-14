//! zigbee-herdsman 11.3.0 `interviewQuirks`: devices whose interview fails but that work once
//! their modelID (sent by the device itself, often in a read response) is known. A match
//! completes the interview and fills in what the device didn't say.

use serde_json::Value as Json;

use model::database::DeviceRecord;
use protocol::types::DeviceType;

/// What a quirk fills in when the device left it unknown (herdsman's `lookup` values).
#[derive(Default)]
struct Info {
    end_device: bool,
    manuf_id: Option<u16>,
    manuf_name: Option<&'static str>,
    battery: bool,
}

const BATTERY_END_DEVICE: Info = Info {
    end_device: true,
    manuf_id: None,
    manuf_name: None,
    battery: true,
};
const NOTHING: Info = Info {
    end_device: false,
    manuf_id: None,
    manuf_name: None,
    battery: false,
};

/// A line of [`LOOKUP`]: herdsman's key (for reading), the test of a modelID, what it sets.
type Quirk = (&'static str, fn(&str) -> bool, Info);

/// herdsman's `lookup`, in its order (the first key that matches wins). Its keys are regexes
/// applied with `modelID.match(key)`, so they match anywhere in the modelID unless anchored.
const LOOKUP: &[Quirk] = &[
    (
        "^3R.*?Z",
        |m| m.strip_prefix("3R").is_some_and(|r| r.contains('Z')),
        BATTERY_END_DEVICE,
    ),
    (
        "lumi..*",
        // "lumi" and at least one character after it, anywhere
        |m| m.match_indices("lumi").any(|(i, _)| m.len() > i + 4),
        Info {
            end_device: true,
            manuf_id: Some(4151),
            manuf_name: Some("LUMI"),
            battery: true,
        },
    ),
    (
        "TERNCY-PP01",
        |m| m.contains("TERNCY-PP01"),
        Info {
            end_device: true,
            manuf_id: Some(4648),
            manuf_name: Some("TERNCY"),
            battery: true,
        },
    ),
    ("3RWS18BZ", |m| m.contains("3RWS18BZ"), NOTHING),
    (
        "MULTI-MECI--EA01",
        |m| m.contains("MULTI-MECI--EA01"),
        NOTHING,
    ),
    ("MOT003", |m| m.contains("MOT003"), NOTHING),
    ("C-ZB-SEDC", |m| m.contains("C-ZB-SEDC"), NOTHING),
    ("C-ZB-SEMO", |m| m.contains("C-ZB-SEMO"), NOTHING),
    ("CS-T9C-A0-BG", |m| m.contains("CS-T9C-A0-BG"), NOTHING),
    ("SNZB-01", |m| m.contains("SNZB-01"), NOTHING),
    ("3011", |m| m.contains("3011"), BATTERY_END_DEVICE),
    (
        "Smart Siren",
        |m| m.contains("Smart Siren"),
        Info {
            end_device: false,
            manuf_id: None,
            manuf_name: Some("AduroSmart Eria"),
            battery: false,
        },
    ),
    (
        "^ZHOT[12]01",
        |m| m.starts_with("ZHOT101") || m.starts_with("ZHOT201"),
        NOTHING,
    ),
];

/// herdsman `interviewQuirks` on a device whose interview failed: whether it counts as
/// interviewed anyway. Fills in what the device left unknown.
pub(super) fn apply(d: &mut DeviceRecord) -> bool {
    // herdsman's genBasic: what the device reported, cached
    let basic = |d: &DeviceRecord, a: &str| {
        d.endpoints
            .values()
            .find_map(|e| e.cached_attribute("genBasic", a))
            .and_then(Json::as_str)
            .map(String::from)
    };
    if d.model_id.is_none() {
        d.model_id = basic(d, "modelId");
    }
    if d.manuf_name.is_none() {
        d.manuf_name = basic(d, "manufacturerName");
    }
    let model = d.model_id.clone().unwrap_or_default();
    let manuf = d.manuf_name.clone().unwrap_or_default();

    // Tuya: `^TS\d*$` with `^_TZ.*_.*$` or `^_TYZB01_.*$`
    let tuya_model = d.model_id.is_some()
        && model
            .strip_prefix("TS")
            .is_some_and(|r| r.bytes().all(|b| b.is_ascii_digit()));
    let tuya_manuf =
        manuf.strip_prefix("_TZ").is_some_and(|r| r.contains('_')) || manuf.starts_with("_TYZB01_");
    if manuf == "HOBEIAN" || (tuya_model && tuya_manuf) {
        d.power_source.get_or_insert_with(|| "Battery".into());
        return true;
    }
    // Control4 answers no genBasic reads; its node descriptor (manufacturer code 0xabcd) says
    // enough
    if d.manuf_id == Some(0xabcd) {
        d.manuf_name = Some("Control4".into());
        d.model_id = Some("C4-Zigbee".into());
        d.power_source = Some("Mains (single phase)".into());
        return true;
    }
    let Some((key, _, info)) = (d.model_id.is_some())
        .then(|| LOOKUP.iter().find(|(_, matches, _)| matches(&model)))
        .flatten()
    else {
        return false;
    };
    tracing::debug!(
        "Interview procedure failed but got modelID matching '{key}', assuming interview succeeded"
    );
    if d.device_type == DeviceType::Unknown && info.end_device {
        d.device_type = DeviceType::EndDevice;
    }
    if d.manuf_id.is_none() {
        d.manuf_id = info.manuf_id;
    }
    if d.manuf_name.is_none() {
        d.manuf_name = info.manuf_name.map(String::from);
    }
    // `(powerSource || info.powerSource) ?? Unknown`
    let power = if info.battery { "Battery" } else { "Unknown" };
    d.power_source.get_or_insert_with(|| power.into());
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(model: Option<&str>, manuf: Option<&str>) -> DeviceRecord {
        let mut d: DeviceRecord = serde_json::from_value(serde_json::json!({
            "id": 2, "type": "Unknown", "ieeeAddr": "0x00124b0000000001", "nwkAddr": 1,
            "epList": [], "endpoints": {}, "interviewCompleted": false, "meta": {}
        }))
        .unwrap();
        d.model_id = model.map(String::from);
        d.manuf_name = manuf.map(String::from);
        d
    }

    /// Values from zigbee-herdsman 11.3.0 `interviewQuirks`.
    #[test]
    fn quirks_of_zigbee_herdsman() {
        let mut d = device(Some("TS0202"), Some("_TZ3000_abc"));
        assert!(apply(&mut d));
        assert_eq!(d.power_source.as_deref(), Some("Battery"));
        assert_eq!(d.device_type, DeviceType::Unknown);

        let mut d = device(Some("lumi.sensor_magnet"), None);
        assert!(apply(&mut d));
        assert_eq!(
            (d.device_type, d.manuf_id, d.manuf_name.as_deref()),
            (DeviceType::EndDevice, Some(4151), Some("LUMI"))
        );

        // `^3R.*?Z` comes first: 3RWS18BZ is a battery end device
        let mut d = device(Some("3RWS18BZ"), None);
        assert!(apply(&mut d));
        assert_eq!(d.device_type, DeviceType::EndDevice);

        // new in 11.3.0: Develco ZHOT201 / ZHOT101; nothing known stays Unknown
        let mut d = device(Some("ZHOT201"), Some("frient A/S"));
        assert!(apply(&mut d));
        assert_eq!(d.power_source.as_deref(), Some("Unknown"));
        assert_eq!(d.device_type, DeviceType::Unknown);
        assert!(!apply(&mut device(Some("ZHOT301"), None)));

        // unanchored: NCZ-3011-HA
        let mut d = device(Some("NCZ-3011-HA"), None);
        assert!(apply(&mut d));
        assert_eq!(d.power_source.as_deref(), Some("Battery"));

        let mut d = device(Some("Smart Siren"), None);
        assert!(apply(&mut d));
        assert_eq!(d.manuf_name.as_deref(), Some("AduroSmart Eria"));

        let mut d = device(None, None);
        d.manuf_id = Some(0xabcd);
        assert!(apply(&mut d));
        assert_eq!(
            (d.model_id.as_deref(), d.manuf_name.as_deref()),
            (Some("C4-Zigbee"), Some("Control4"))
        );

        assert!(!apply(&mut device(Some("lumi"), None)));
        assert!(!apply(&mut device(None, None)));
        assert!(!apply(&mut device(Some("SNZB-02"), None)));
    }
}
