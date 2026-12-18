//! Heatzy micro-duo (hc 26.139.0): the Bluetooth OTA window of endpoint 11 (`bleOtaControl`).

use serde_json::json;

use super::*;

fn micro_duo(endpoints: &[(u8, &[u16], &[u16])]) -> DeviceRecord {
    let mut dev = with_endpoints(tuya_device("micro-duo", "Heatzy"), endpoints);
    dev.device_type = DeviceType::Router;
    dev
}

#[test]
fn ble_ota_window() {
    let reg = registry();
    let dev = micro_duo(&[(1, &[], &[]), (10, &[6], &[]), (11, &[0xfc01], &[])]);
    let def = def_of(&reg, &dev, "micro-duo");
    let r = set_with(
        &reg,
        &def,
        &dev,
        json!({}),
        json!({"ble_ota": "ON"}),
        "ble_ota",
    )
    .unwrap();
    let [command, read] = &r.actions[..] else {
        panic!("{:?}", r.actions)
    };
    assert!(
        matches!(command, Action::Zcl(ZclAction::Command(c)) if c.cluster == "heatzyBleOta" && c.command == CommandKey::Name("startBleOta".into()) && c.endpoint == Some(11)),
        "{command:?}"
    );
    // the state is the one read back
    assert!(r.state.is_empty());
    let read_back = |values| {
        continue_with(&reg, &def, &dev, json!({}), read, values)
            .unwrap()
            .state
    };
    assert_eq!(
        read_back(json!({"state": 0})),
        data(json!({"ble_ota": "OFF"}))
    );
    assert_eq!(
        read_back(json!({"state": 2})),
        data(json!({"ble_ota": "ON"}))
    );

    let e = set_with(
        &reg,
        &def,
        &dev,
        json!({}),
        json!({"ble_ota": "on"}),
        "ble_ota",
    )
    .unwrap_err();
    assert!(
        format!("{e:#}").contains("ble_ota accepts only ON or OFF"),
        "{e:#}"
    );
    let old = micro_duo(&[(1, &[], &[]), (10, &[6], &[])]);
    let e = set_with(
        &reg,
        &def,
        &old,
        json!({}),
        json!({"ble_ota": "OFF"}),
        "ble_ota",
    )
    .unwrap_err();
    assert!(
        format!("{e:#}").contains(
            "BLE OTA endpoint is unavailable; update the device firmware and re-interview it"
        ),
        "{e:#}"
    );

    // `ble_ota_status` (an enumLookup of attribute `{ID: 0}`): herdsman's `getAttributeValue`
    // finds the attribute under its name `state` in the device's custom cluster
    let report = |state| ZclMessage {
        endpoint: 11,
        ..msg("heatzyBleOta", "attributeReport", json!({ "state": state }))
    };
    assert_eq!(
        convert(&reg, &def, &dev, report(0)),
        json!({"ble_ota_status_ble_ota": "disabled", "ble_ota": "OFF"})
    );
    assert_eq!(
        convert(&reg, &def, &dev, report(3)),
        json!({"ble_ota_status_ble_ota": "receiving", "ble_ota": "ON"})
    );
}
