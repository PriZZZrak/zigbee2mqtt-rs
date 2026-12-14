//! Tuya datapoint covers: herdsman's `legacy.fromZigbee.tuya_cover`,
//! `legacy.toZigbee.tuya_cover_control` / `tuya_cover_options` and TS0601_cover_1's tilt.

use serde_json::{Value as Json, json};

use super::*;

/// A VALUE datapoint (4 bytes, big endian).
fn cover(reg: &Registry, manufacturer: &str) -> (Arc<Definition>, DeviceRecord) {
    let dev = tuya_device("TS0601", manufacturer);
    let def = reg.find_device(&dev).expect("TS0601_cover_1");
    (def, dev)
}

#[test]
fn legacy_cover_reports_position_like_herdsman() {
    let reg = registry();
    let (def, dev) = cover(&reg, "_TZE200_5zbp6j0u");
    let state = |dps| convert(&reg, &def, &dev, report(dps));
    assert_eq!(
        state(json!([value_dp(2, 30)])),
        json!({"running": true, "position": 30, "state": "OPEN"})
    );
    assert_eq!(
        state(json!([value_dp(3, 0)])),
        json!({"running": false, "position": 0, "state": "CLOSE"})
    );
    // not calibrated yet: no position
    assert_eq!(state(json!([value_dp(3, 0xc8)])), json!({"running": false}));
    assert_eq!(
        state(json!([value_dp(105, 200)])),
        json!({"motor_speed": 200})
    );
    // only _TZE204_wzre8hu2 has a slat angle
    assert_eq!(state(json!([value_dp(21, 45)])), json!({}));

    // coverPositionInvert
    let (def, dev) = cover(&reg, "_TZE200_xuzcvlku");
    assert_eq!(
        convert(&reg, &def, &dev, report(json!([value_dp(3, 30)]))),
        json!({"running": false, "position": 70, "state": "OPEN"})
    );
}

/// Not all covers report arrival: `running: false` is published 3 s after the last move report.
#[test]
fn legacy_cover_running_timer() {
    let reg = registry();
    let (def, dev) = cover(&reg, "_TZE200_5zbp6j0u");
    let empty = Payload::new();
    let dev = &Arc::new(dev.test_copy());
    let meta = tuya_meta(&reg, &def, dev, &empty, None);
    let cancel = Action::CancelTimers {
        key: "running_timer_1".into(),
    };
    assert_eq!(
        reg.respond(&def, &report(json!([value_dp(2, 30)])), &meta.meta),
        vec![
            cancel.clone(),
            Action::Timer {
                key: "running_timer_1".into(),
                ms: 3000,
                action: Box::new(Action::PublishState(Payload::from_iter([(
                    "running".into(),
                    json!(false)
                )]))),
            }
        ]
    );
    assert_eq!(
        reg.respond(&def, &report(json!([value_dp(3, 30)])), &meta.meta),
        vec![cancel]
    );
}

#[test]
fn legacy_cover_control_and_options_like_herdsman() {
    let reg = registry();
    let (def, dev) = cover(&reg, "_TZE200_5zbp6j0u");
    let set = |payload: Json, key: &str| set_with(&reg, &def, &dev, json!({}), payload, key);
    let r = set(json!({"position": 30}), "position").unwrap();
    assert_eq!(frames(&r.actions), [vec![2, 2, 0, 4, 0, 0, 0, 30]]);
    assert!(r.state.is_empty());
    // default state enums: close 2, open 0, stop 1
    let r = set(json!({"state": "CLOSE"}), "state").unwrap();
    assert_eq!(frames(&r.actions), [vec![1, 4, 0, 1, 2]]);
    let r = set(json!({"state": "stop"}), "state").unwrap();
    assert_eq!(frames(&r.actions), [vec![1, 4, 0, 1, 1]]);
    assert_eq!(
        set(json!({"position": 101}), "position")
            .unwrap_err()
            .to_string(),
        "Tuya_cover_control: Curtain motor position is out of range"
    );
    assert_eq!(
        set(json!({"state": "TOGGLE"}), "state")
            .unwrap_err()
            .to_string(),
        "Tuya_cover_control: Invalid command received"
    );
    let r = set(
        json!({"options": {"reverse_direction": true, "motor_speed": 120}}),
        "options",
    )
    .unwrap();
    assert_eq!(
        frames(&r.actions),
        [vec![5, 4, 0, 1, 1], vec![105, 2, 0, 4, 0, 0, 0, 120]]
    );
    assert_eq!(
        set(json!({"options": {"motor_speed": 256}}), "options")
            .unwrap_err()
            .to_string(),
        "Tuya_cover_control: Motor speed is out of range"
    );

    // coverPositionInvert, coverStateOverride
    let (def, dev) = cover(&reg, "_TZE200_wmcdj3aq");
    let set = |payload: Json, key: &str| set_with(&reg, &def, &dev, json!({}), payload, key);
    let r = set(json!({"position": 30}), "position").unwrap();
    assert_eq!(frames(&r.actions), [vec![2, 2, 0, 4, 0, 0, 0, 70]]);
    let r = set(json!({"state": "CLOSE"}), "state").unwrap();
    assert_eq!(frames(&r.actions), [vec![1, 4, 0, 1, 0]]);
}

/// `TS0601_cover_1_tilt`: the slat angle on datapoint 21, 0-180°.
#[test]
fn ts0601_cover_1_tilt_like_herdsman() {
    let reg = registry();
    let (def, dev) = cover(&reg, "_TZE204_wzre8hu2");
    assert_eq!(
        convert(&reg, &def, &dev, report(json!([value_dp(21, 45)]))),
        json!({"tilt": 25, "flip_angle": 45})
    );
    assert_eq!(
        convert(&reg, &def, &dev, report(json!([value_dp(21, 250)]))),
        json!({"tilt": 100, "flip_angle": 180})
    );
    let set = |payload: Json, key: &str| set_with(&reg, &def, &dev, json!({}), payload, key);
    let r = set(json!({"tilt": 50}), "tilt").unwrap();
    assert_eq!(frames(&r.actions), [vec![21, 2, 0, 4, 0, 0, 0, 90]]);
    assert_eq!(Json::Object(r.state), json!({"tilt": 50, "flip_angle": 90}));
    let r = set(json!({"flip_angle": 200}), "flip_angle").unwrap();
    assert_eq!(frames(&r.actions), [vec![21, 2, 0, 4, 0, 0, 0, 180]]);
    assert_eq!(
        Json::Object(r.state),
        json!({"tilt": 100, "flip_angle": 180})
    );
    assert!(
        set(json!({"tilt": "abc"}), "tilt")
            .unwrap_err()
            .to_string()
            .contains("'tilt' is not a number, got string (abc)")
    );
}

/// TS0301_dual_rail (herdsman-converters 26.139.0): the current positions (top 3, bottom 102)
/// come from the last raw report of a number of 4 bytes up to 100; set positions must be
/// 0 - 100, and both rails in one message send the top rail first.
#[test]
fn ts0301_dual_rail_positions() {
    let reg = registry();
    let dev = tuya_device("TS0301", "_TZE210_inpjmc0h");
    let def = reg.find_device(&dev).expect("TS0301_dual_rail");
    let report = |dps: Json| convert(&reg, &def, &dev, report(dps));
    assert_eq!(
        report(json!([
            value_dp(3, 30),
            value_dp(102, 40),
            value_dp(102, 250)
        ])),
        json!({"state_top": "OPEN", "position_top": 30, "state_bottom": "OPEN", "position_bottom": 60})
    );
    // a STATUS (enum) report of the same datapoint isn't a position
    assert_eq!(report(json!([enum_dp(3, 1)])), json!({}));
    assert_eq!(
        report(json!([value_dp(102, 100)])),
        json!({"state_bottom": "CLOSE", "position_bottom": 0})
    );

    let dev = Arc::new(dev.test_copy());
    let set = |message: Json| {
        let message = data(message);
        let meta = tuya_meta(&reg, &def, &dev, &message, None);
        let key = message.keys().next().cloned().unwrap();
        let value = message[&key].clone();
        reg.convert_set(&def, &key, &value, &meta)
    };
    let r = set(json!({"position_bottom": 30, "position_top": 70})).unwrap();
    assert_eq!(
        frames(&r.actions),
        [
            vec![2, 2, 0, 4, 0, 0, 0, 70],
            vec![101, 2, 0, 4, 0, 0, 0, 70]
        ]
    );
    assert!(r.state.is_empty(), "not optimistic");
    let e = set(json!({"position_top": 120})).unwrap_err().to_string();
    assert_eq!(e, "Position must be between 0 and 100");
    let r = set(json!({"state_top": "open"})).unwrap();
    assert_eq!(frames(&r.actions), [vec![1, 4, 0, 1, 1]]);
}

/// TS0601_cover_4 (herdsman-converters 26.139.0): in tilt mode (datapoint 101 = 0, kept in
/// `device.meta.openingMode`) the position is published, and exposed, as the tilt; a mode change
/// carries the current position over and changes the exposes.
#[test]
fn ts0601_cover_4_tilt_mode() {
    let reg = registry();
    let (def, dev) = cover(&reg, "_TZE200_zah67ekd");
    let lift = json!({"position": 40});
    assert_eq!(
        convert_in(
            &reg,
            &def,
            &dev,
            lift.clone(),
            report(json!([enum_dp(101, 0)]))
        ),
        json!({"opening_mode": "tilt", "tilt": 40})
    );
    // datapoint 101 before the position in the same message counts; the carried-over tilt stays
    // (herdsman merges `{...from(), ...result}`)
    assert_eq!(
        convert_in(
            &reg,
            &def,
            &dev,
            lift,
            report(json!([enum_dp(101, 0), value_dp(2, 30)]))
        ),
        json!({"opening_mode": "tilt", "tilt": 40, "state": "OPEN"})
    );
    let empty = Payload::new();
    let lift_dev = Arc::new(dev.test_copy());
    let meta = tuya_meta(&reg, &def, &lift_dev, &empty, None);
    assert_eq!(
        reg.respond(&def, &report(json!([enum_dp(101, 0)])), &meta.meta),
        [
            Action::set_device_field(DeviceField::Meta("openingMode".into()), "tilt"),
            Action::ExposesChanged,
        ]
    );

    let mut tilt = dev.test_copy();
    tilt.meta.insert("openingMode".into(), json!("tilt"));
    assert_eq!(
        convert_in(
            &reg,
            &def,
            &tilt,
            json!({}),
            report(json!([value_dp(3, 0)]))
        ),
        json!({"tilt": 0, "state": "CLOSE"})
    );
    let cover_features = |dev: &DeviceRecord| {
        let exposes = def.exposes_for_with(Some(dev), &empty);
        let cover = exposes.into_iter().find(|e| e.kind == "cover").unwrap();
        cover
            .features
            .unwrap()
            .iter()
            .map(|f| f.name.clone().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(cover_features(&tilt), ["state", "tilt"]);
    assert_eq!(cover_features(&dev), ["state", "position"]);
    let tilt = Arc::new(tilt);
    let meta = tuya_meta(&reg, &def, &tilt, &empty, None);
    assert!(
        reg.respond(&def, &report(json!([enum_dp(101, 0)])), &meta.meta)
            .is_empty()
    );
}
