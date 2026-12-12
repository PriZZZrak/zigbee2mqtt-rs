//! herdsman's legacy Tuya thermostats (lib/legacy.ts): `tuya_thermostat` with its presets meta,
//! ETOP's `etop_thermostat` and the weekly schedule. Expected values worked out from herdsman's
//! code.

use serde_json::{Value as Json, json};

use super::*;

/// TS0601_thermostat: `thermostatPresets`, `thermostatSystemModes3` (on the force datapoint).
#[test]
fn legacy_thermostat_reports() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_ckud7u2l");
    let state = |dp| convert(&reg, &def, &dev, report(json!([dp])));
    assert_eq!(
        state(value_dp(2, 215)),
        json!({"current_heating_setpoint": 21.5})
    );
    // a negative value: -20 tenths
    assert_eq!(
        state(value_dp(3, (-20i32).cast_unsigned())),
        json!({"local_temperature": -2})
    );
    assert_eq!(
        state(enum_dp(4, 0)),
        json!({"preset": "away", "away_mode": "ON"})
    );
    assert_eq!(
        state(enum_dp(4, 2)),
        json!({"preset": "manual", "away_mode": "OFF"})
    );
    // not a preset: nothing
    assert_eq!(state(enum_dp(4, 9)), json!({}));
    assert_eq!(
        state(value_dp(109, 30)),
        json!({"position": 30, "running_state": "heat"})
    );
    assert_eq!(
        state(value_dp(109, 0)),
        json!({"position": 0, "running_state": "idle"})
    );
    assert_eq!(
        state(enum_dp(106, 1)),
        json!({"system_mode": "heat", "force": "open"})
    );
    assert_eq!(state(enum_dp(111, 2)), json!({"week": "7"}));
    assert_eq!(state(bool_dp(116, true)), json!({"auto_lock": "AUTO"}));
    assert_eq!(
        state(raw_dp(104, &[1, 5, 8])),
        json!({"window_detection": "ON", "window_detection_params": {"temperature": 5, "minutes": 8}})
    );
    // bit 6 of the hour marks the current entry
    let schedule = [
        0x46, 0, 20, 8, 0, 15, 11, 30, 15, 12, 30, 15, 17, 30, 20, 22, 0, 15,
    ];
    assert_eq!(
        state(raw_dp(112, &schedule)),
        json!({
            "workdays": [
                {"hour": 6, "minute": 0, "temperature": 20, "current": true},
                {"hour": 8, "minute": 0, "temperature": 15},
                {"hour": 11, "minute": 30, "temperature": 15},
                {"hour": 12, "minute": 30, "temperature": 15},
                {"hour": 17, "minute": 30, "temperature": 20},
                {"hour": 22, "minute": 0, "temperature": 15},
            ],
            "workdays_schedule": "06:00/20°C 08:00/15°C 11:30/15°C 12:30/15°C 17:30/20°C 22:00/15°C",
        })
    );
    // only the first datapoint of a message
    assert_eq!(
        convert(
            &reg,
            &def,
            &dev,
            report(json!([value_dp(21, 80), value_dp(2, 200)]))
        ),
        json!({"battery": 80})
    );
}

#[test]
fn legacy_thermostat_set() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_ckud7u2l");
    let def = (&*def, &dev);
    let sent = |key, value| request(&set(&reg, def, key, value).unwrap()).1;
    let err = |key, value| set(&reg, def, key, value).unwrap_err().to_string();
    assert_eq!(
        sent("current_heating_setpoint", json!(21.5)),
        [2, 2, 0, 4, 0, 0, 0, 215]
    );
    assert_eq!(
        err("current_heating_setpoint", json!("21")),
        "Value is not a number, got string (21)"
    );
    // two's complement
    assert_eq!(
        sent("local_temperature_calibration", json!(-1.5)),
        [44, 2, 0, 4, 255, 255, 255, 241]
    );
    // TS0601_thermostat sets the system mode through the force datapoint
    assert_eq!(sent("system_mode", json!("off")), [106, 4, 0, 1, 2]);
    assert_eq!(
        err("system_mode", json!("cool")),
        "TRV system mode cool is not recognized."
    );
    assert_eq!(sent("preset", json!("eco")), [4, 4, 0, 1, 4]);
    assert_eq!(err("preset", json!("x")), "TRV preset x is not recognized.");
    assert_eq!(sent("away_mode", json!("ON")), [4, 4, 0, 1, 0]);
    // OFF is the schedule preset
    assert_eq!(sent("away_mode", json!("OFF")), [4, 4, 0, 1, 1]);
    assert_eq!(sent("force", json!("close")), [106, 4, 0, 1, 2]);
    assert_eq!(
        sent("min_temperature", json!(5)),
        [102, 2, 0, 4, 0, 0, 0, 5]
    );
    assert_eq!(
        sent("away_preset_days", json!(3)),
        [117, 2, 0, 4, 0, 0, 0, 3]
    );
    assert_eq!(sent("window_detection", json!("ON")), [104, 0, 0, 1, 1]);
    // Buffer.from([300]) is 44
    assert_eq!(
        sent(
            "window_detect",
            json!({"detect": "on", "temperature": 5, "minutes": 300})
        ),
        [104, 0, 0, 3, 1, 5, 44]
    );

    let r = set(&reg, def, "week", json!("6+1")).unwrap();
    assert_eq!(request(&r).1, [111, 4, 0, 1, 1]);
    assert_eq!(Json::Object(r.state), json!({"week": "6+1"}));

    let program = "06:00/20°C 08:00/15°C 11:30/15°C 12:30/15°C 17:30/20°C 22:00/15°C";
    let mut expected = vec![112, 0, 0, 18];
    expected.extend([
        6, 0, 20, 8, 0, 15, 11, 30, 15, 12, 30, 15, 17, 30, 20, 22, 0, 15,
    ]);
    assert_eq!(sent("workdays_schedule", json!(program)), expected);
    assert_eq!(
        err(
            "holidays_schedule",
            json!("25:00/20°C 08:00/15°C 11:30/15°C 12:30/15°C 17:30/20°C 22:00/15°C")
        ),
        "Invalid hour, minute or temperature of:25:00/20°C"
    );

    // a value out of range is left out: the last temperature makes the payload shorter
    let item = |h, t| json!({"hour": h, "minute": 0, "temperature": t});
    let holidays = json!({"holidays": [
        item(6, 20), item(8, 15), item(11, 15), item(12, 15), item(17, 20), item(22, 40)
    ]});
    let mut expected = vec![113, 0, 0, 17];
    expected.extend([6, 0, 20, 8, 0, 15, 11, 0, 15, 12, 0, 15, 17, 0, 20, 22, 0]);
    assert_eq!(sent("schedule", holidays), expected);
}

/// GS361A-H04: `tuyaThermostatPresetToSystemMode` and Siterwell's window detection.
#[test]
fn legacy_thermostat_preset_to_system_mode() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_zivfvd7h");
    assert_eq!(
        convert(&reg, &def, &dev, report(json!([enum_dp(4, 1)]))),
        json!({"preset": "schedule", "away_mode": "OFF", "system_mode": "auto"})
    );
    assert_eq!(
        convert(&reg, &def, &dev, report(json!([bool_dp(18, true)]))),
        json!({"window_detection": "ON"})
    );
    let def = (&*def, &dev);
    let sent = |key, value| request(&set(&reg, def, key, value).unwrap()).1;
    assert_eq!(sent("system_mode", json!("heat")), [4, 4, 0, 1, 2]);
    assert_eq!(sent("window_detection", json!("ON")), [18, 1, 0, 1, 1]);
    assert_eq!(sent("valve_detection", json!("OFF")), [20, 1, 0, 1, 0]);
}

/// D3-DPWK-TY: the fan mode, next to `tuya_dimmer`.
#[test]
fn legacy_thermostat_fan_mode() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "6dfgetq", "_TZE200_abcdefgh");
    assert_eq!(
        convert(&reg, &def, &dev, report(json!([enum_dp(5, 3)]))),
        json!({"fan_mode": "auto"})
    );
    let def = (&*def, &dev);
    let r = set(&reg, def, "fan_mode", json!("high")).unwrap();
    assert_eq!(request(&r).1, [5, 4, 0, 1, 2]);
    assert_eq!(
        set(&reg, def, "fan_mode", json!("turbo"))
            .unwrap_err()
            .to_string(),
        "TRV fan mode turbo is not recognized."
    );
}

/// ETOP HT-08: `etop_thermostat` (temperatures as strings) and the weekly schedule on
/// datapoints 101..107.
#[test]
fn legacy_etop_thermostat() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_wv90ladg");
    let state = |dp| convert(&reg, &def, &dev, report(json!([dp])));
    assert_eq!(
        state(value_dp(2, 215)),
        json!({"current_heating_setpoint": "21.5"})
    );
    assert_eq!(
        state(enum_dp(4, 1)),
        json!({"system_mode": "heat", "away_mode": "ON", "preset": "away"})
    );
    assert_eq!(state(bool_dp(1, false)), json!({"system_mode": "off"}));
    assert_eq!(state(bool_dp(1, true)), json!({}));
    assert_eq!(
        state(value_dp(13, 0b01_0101)),
        json!({
            "high_temperature": "ON",
            "low_temperature": "OFF",
            "internal_sensor_error": "ON",
            "external_sensor_error": "OFF",
            "battery_low": true,
            "device_offline": "OFF",
        })
    );
    // 06:00 21.5, 10:00 15.0, 18:00 21.0, 22:00 15.0
    let day = [
        0x01, 0x68, 0x00, 0xd7, 0x02, 0x58, 0x00, 0x96, 0x04, 0x38, 0x00, 0xd2, 0x05, 0x28, 0x00,
        0x96,
    ];
    let transitions = json!([
        {"time": 360, "heating_setpoint": "21.5"},
        {"time": 600, "heating_setpoint": "15.0"},
        {"time": 1080, "heating_setpoint": "21.0"},
        {"time": 1320, "heating_setpoint": "15.0"},
    ]);
    assert_eq!(
        state(raw_dp(101, &day)),
        json!({"weekly_schedule": {"days": ["monday"], "transitions": transitions}})
    );
    assert_eq!(
        state(raw_dp(107, &day))["weekly_schedule"]["days"],
        json!(["away_or_vacation"])
    );

    let def = (&*def, &dev);
    // on, a pause, then the mode
    let r = set(&reg, def, "system_mode", json!("heat")).unwrap();
    assert_eq!(
        steps(&r),
        [
            json!([1, 1, 0, 1, 1]),
            json!({"wait": 500}),
            json!([4, 4, 0, 1, 0])
        ]
    );
    let r = set(&reg, def, "system_mode", json!("off")).unwrap();
    assert_eq!(steps(&r), [json!([1, 1, 0, 1, 0])]);
    let r = set(&reg, def, "away_mode", json!("ON")).unwrap();
    assert_eq!(steps(&r)[2], json!([4, 4, 0, 1, 1]));
    let r = set(&reg, def, "away_mode", json!("OFF")).unwrap();
    assert_eq!(steps(&r), [json!([4, 4, 0, 1, 0])]);
}

/// `tuya_thermostat_weekly_schedule`: a day on its datapoint, padded with the last transition.
#[test]
fn legacy_weekly_schedule_set() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_wv90ladg");
    let def = (&*def, &dev);
    let day = |mode, numoftrans, n| {
        let t = [
            json!({"transitionTime": 360, "heatSetpoint": 21.5}),
            json!({"transitionTime": 1320, "heatSetpoint": 15}),
        ];
        let transitions: Vec<Json> = t.iter().cycle().take(n).cloned().collect();
        json!({"0": {"dayofweek": 2, "numoftrans": numoftrans, "mode": mode, "transitions": transitions}})
    };
    let r = set(&reg, def, "weekly_schedule", day(1, 2, 2)).unwrap();
    // Tuesday is datapoint 101 - 1 + 2
    let mut expected = vec![102, 0, 0, 16, 1, 104, 0, 215];
    expected.extend([5, 40, 0, 150].repeat(3));
    assert_eq!(request(&r).1, expected);
    let err = |v| {
        set(&reg, def, "weekly_schedule", v)
            .unwrap_err()
            .to_string()
    };
    assert_eq!(err(day(2, 2, 2)), "Invalid mode: 2 for device undefined");
    assert_eq!(
        err(day(1, 3, 2)),
        "Invalid numoftrans provided. Real: 2 provided 3 for device undefined"
    );
    assert_eq!(
        err(day(1, 5, 5)),
        "Too more transitions provided. Provided: 5 but supports only 5 for device undefined"
    );
}
