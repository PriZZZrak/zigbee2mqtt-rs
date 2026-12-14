//! Heiman radar sensors (`definitions/heiman/base/local.rhai`): expected values from
//! herdsman-converters 26.125.0's heiman.ts extends, run in node on the same values.

use serde_json::json;

use super::*;

#[test]
fn heiman_radar_tables_and_sense() {
    let reg = registry();
    let dev = device("HS2FD-EF1-3.0");
    let def = def_of(&reg, &dev, "HS2FD-EF1-3.0");
    let set =
        |key: &str, value: Json| set_with(&reg, &def, &dev, json!({}), json!({ key: value }), key);

    let r = set("cell_mounted_table", json!("-1000,1000,-2000,2000,2500")).unwrap();
    let bytes = json!([24, 252, 232, 3, 48, 248, 208, 7, 196, 9]);
    assert_eq!(
        write_of(&r.actions[0]),
        (
            "heimanClusterRadar",
            &("cellMountedTable".into(), Some(0x41), bytes.clone()),
            None
        )
    );
    assert!(r.state.is_empty());
    let thrown = |r: anyhow::Result<SetResult>, message: &str| {
        let e = r.unwrap_err().to_string();
        assert!(e.starts_with(&format!("Runtime error: {message} @")), "{e}");
    };
    thrown(
        set("cell_mounted_table", json!("-1000,1000,-2000,2000,9999")),
        "Values out of range for Cell Mounted Table.",
    );
    thrown(
        set("cell_mounted_table", json!("1,2")),
        "cell_mounted_table must be a string with 5 comma-separated values (e.g., '-2000,2000,-2500,2500,2300')",
    );
    let report = msg(
        "heimanClusterRadar",
        "attributeReport",
        json!({ "cellMountedTable": bytes }),
    );
    assert_eq!(
        convert(&reg, &def, &dev, report),
        json!({"cell_mounted_table": "-1000,1000,-2000,2000,2500"})
    );

    let r = set("enable_indicator", json!("x")).unwrap();
    assert_eq!(
        write_of(&r.actions[0]),
        (
            "heimanClusterRadar",
            &("enableIndicator".into(), Some(0x20), json!(1)),
            None
        )
    );

    let sense = msg(
        "msOccupancySensing",
        "attributeReport",
        json!({"occupancy": 35}),
    );
    assert_eq!(
        convert(&reg, &def, &dev, sense),
        json!({"occupancy": true, "sensor_status": "activity", "fall_status": "fall_alarm"})
    );
}

/// HS9MS-E's camera settings (herdsman-converters 26.139.0): `wifi_rssi` is a signed byte, the
/// image size and video duration are checked integers, the texts checked by
/// `validateCameraText` (UTF-8 bytes) and their own rules; `camera_status` is the octet string
/// in hexadecimal.
#[test]
fn hs9ms_e_camera() {
    let reg = registry();
    let dev = device("HS9MS-E");
    let def = def_of(&reg, &dev, "HS9MS-E");
    let set =
        |key: &str, value: Json| set_with(&reg, &def, &dev, json!({}), json!({ key: value }), key);
    let written = |key: &str, value: Json| {
        let r = set(key, value).unwrap();
        let (cluster, (attribute, _, v), _) = write_of(&r.actions[0]);
        (cluster.to_string(), attribute.clone(), v.clone())
    };
    let thrown = |key: &str, value: Json| {
        let e = set(key, value).unwrap_err().to_string();
        // Rhai's wrapper (`Runtime error: <message> @ ..` or `<message> (line ..)`) cut off
        let e = e.strip_prefix("Runtime error: ").unwrap_or(&e);
        let e = e.split(" @").next().unwrap_or(e);
        e.split(" (line").next().unwrap_or(e).to_string()
    };

    let report = |data: Json| {
        convert(
            &reg,
            &def,
            &dev,
            msg("heimanClusterSpecial", "readResponse", data),
        )
    };
    assert_eq!(
        report(json!({ "wifiRssi": 200 })),
        json!({ "wifi_rssi": -56 })
    );
    assert_eq!(
        report(json!({ "wifiRssi": 100 })),
        json!({ "wifi_rssi": 100 })
    );
    assert_eq!(
        report(json!({ "cameraStatus": [1, 2, 0x0a, 0xff, 0, 0, 0, 0, 9] })),
        json!({ "camera_status": "01020aff0000000009" })
    );
    let special =
        |attribute: &str, v: Json| ("heimanClusterSpecial".to_string(), attribute.to_string(), v);
    assert_eq!(
        written("wifi_rssi", json!(-56)),
        special("wifiRssi", json!(200))
    );
    assert_eq!(
        written("camera_image_size", json!(4)),
        special("cameraImageSize", json!(4))
    );
    assert_eq!(
        thrown("camera_image_size", json!(5)),
        "Image size must be an integer from 0 to 4"
    );
    assert_eq!(
        thrown("camera_image_size", json!(1.5)),
        "Image size must be an integer from 0 to 4"
    );
    assert_eq!(
        thrown("camera_video_duration", json!(0)),
        "Video duration must be an integer from 1 to 600"
    );

    assert_eq!(
        written("camera_rtsp_user", json!("admin")),
        special("cameraRtspUser", json!("admin"))
    );
    assert_eq!(
        thrown("camera_rtsp_user", json!("")),
        "RTSP user name must be nonempty and contain no null characters"
    );
    assert_eq!(
        thrown("camera_rtsp_password", json!("a\u{0}b")),
        "RTSP password must be nonempty and contain no null characters"
    );
    // 16 two-byte characters are 32 bytes
    assert_eq!(
        written("wifi_ssid", json!("é".repeat(16))),
        special("wifiSsid", json!("é".repeat(16)))
    );
    assert_eq!(
        thrown("wifi_ssid", json!("é".repeat(17))),
        "Value must be a string of at most 32 bytes"
    );
    assert_eq!(
        written("camera_osd_text", json!("Door\nCam")),
        special("cameraOsdText", json!("Door\nCam"))
    );
    assert_eq!(
        thrown("camera_osd_text", json!("Café")),
        "OSD text must contain only printable ASCII and newlines"
    );

    // `attribute: {ID: 0x0004, type: ENUM8}`
    let r = set("pir_sensitivity_level", json!("high")).unwrap();
    let (_, (_, kind, v), _) = write_of(&r.actions[0]);
    assert_eq!((*kind, v.clone()), (Some(0x30), json!(3)));
}
