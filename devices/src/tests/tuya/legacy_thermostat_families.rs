//! herdsman's legacy Tuya thermostats of a single device each (lib/legacy.ts): Saswell, Evanell,
//! Lidl (`zs`), Moes BRT-100 (`moesS`), Woox, X5H and HY08WE. Expected values worked out from
//! herdsman's code.

use serde_json::json;

use super::*;

/// SEA801-Zigbee: the first datapoint; the schedule enable only reports `auto`.
#[test]
fn saswell_thermostat() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "GbxAXL2\0", "_TYST11_KGbxAXL2");
    let state = |dp| convert(&reg, &def, &dev, report(json!([dp])));
    assert_eq!(
        state(bool_dp(3, true)),
        json!({"heating": "ON", "running_state": "heat"})
    );
    // `value > 6 ? 0xffffffff - value : value` of a signed value
    assert_eq!(
        state(value_dp(27, u32::MAX)),
        json!({"local_temperature_calibration": -1})
    );
    assert_eq!(
        state(value_dp(27, 10)),
        json!({"local_temperature_calibration": 4_294_967_285u64})
    );
    assert_eq!(
        state(value_dp(27, 3)),
        json!({"local_temperature_calibration": 3})
    );
    assert_eq!(
        state(value_dp(102, 215)),
        json!({"local_temperature": 21.5})
    );
    assert_eq!(
        state(enum_dp(107, 2)),
        json!({"schedule_mode": "weekday/weekend"})
    );
    assert_eq!(state(enum_dp(107, 9)), json!({}));
    assert_eq!(state(bool_dp(108, true)), json!({"system_mode": "auto"}));
    assert_eq!(state(bool_dp(108, false)), json!({}));
    assert_eq!(
        state(bool_dp(106, true)),
        json!({"away_mode": "ON", "preset_mode": "away"})
    );

    let def = (&*def, &dev);
    // the state, a pause for older TRVs, the schedule
    let r = set(&reg, def, "system_mode", json!("auto")).unwrap();
    assert_eq!(
        steps(&r),
        [
            json!([101, 1, 0, 1, 1]),
            json!({"wait": 3000}),
            json!([108, 1, 0, 1, 1])
        ]
    );
    let r = set(&reg, def, "system_mode", json!("off")).unwrap();
    assert_eq!(
        steps(&r),
        [
            json!([101, 1, 0, 1, 0]),
            json!({"wait": 3000}),
            json!([108, 1, 0, 1, 0])
        ]
    );
    let sent = |key, value| request(&set(&reg, def, key, value).unwrap()).1;
    assert_eq!(
        sent("current_heating_setpoint", json!(21.5)),
        [103, 2, 0, 4, 0, 0, 0, 215]
    );
    // whole degrees, two's complement
    assert_eq!(
        sent("local_temperature_calibration", json!(-2)),
        [27, 2, 0, 4, 255, 255, 255, 254]
    );
    assert_eq!(sent("anti_scaling", json!("ON")), [130, 1, 0, 1, 1]);
}

/// EZ200: every datapoint of a message; modes 0 / 2 / 3.
#[test]
fn evanell_thermostat() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_dmfguuli");
    let dps = json!([
        value_dp(4, 215),
        value_dp(5, 203),
        enum_dp(2, 3),
        value_dp(6, 80)
    ]);
    assert_eq!(
        convert(&reg, &def, &dev, report(dps)),
        json!({"current_heating_setpoint": 21.5, "local_temperature": 20.3, "system_mode": "off", "battery": 80})
    );
    assert_eq!(
        convert(&reg, &def, &dev, report(json!([enum_dp(2, 1)]))),
        json!({})
    );

    let def = (&*def, &dev);
    let sent = |key, value| request(&set(&reg, def, key, value).unwrap()).1;
    assert_eq!(sent("system_mode", json!("heat")), [2, 4, 0, 1, 2]);
    assert_eq!(sent("system_mode", json!("auto")), [2, 4, 0, 1, 0]);
    assert_eq!(sent("child_lock", json!("LOCK")), [8, 1, 0, 1, 1]);
    assert!(
        set(&reg, def, "system_mode", json!("cool"))
            .unwrap()
            .actions
            .is_empty()
    );
}

/// 368308_2010: half degrees as strings; boost is 60; the last setpoint below boost is what
/// `manual` / `heat` set again (21.5 °C without one).
#[test]
fn zs_thermostat_reports() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_chyvmhay");
    let state = |dp| convert(&reg, &def, &dev, report(json!([dp])));
    assert_eq!(
        state(value_dp(16, 60)),
        json!({"system_mode": "heat", "preset": "boost", "current_heating_setpoint": "30.0"})
    );
    assert_eq!(
        state(value_dp(16, 0)),
        json!({"system_mode": "off", "current_heating_setpoint": "0.0"})
    );
    // above 55: negative
    assert_eq!(
        state(value_dp(104, (-20i32).cast_unsigned())),
        json!({"local_temperature_calibration": "-2.0"})
    );
    assert_eq!(state(value_dp(35, 3)), json!({"voltage": 30}));
    assert_eq!(
        state(enum_dp(2, 2)),
        json!({"system_mode": "auto", "away_mode": "ON", "preset": "holiday"})
    );
    // times in quarter hours; a missing entry is NaN
    let day = state(raw_dp(109, &[1, 34, 25, 40]));
    let at = |k: &str| day[k].clone();
    assert_eq!(
        [
            at("monday_temp_1"),
            at("monday_hour_1"),
            at("monday_minute_1")
        ],
        [json!("17.0"), json!("06"), json!("15")]
    );
    assert_eq!(
        [
            at("monday_temp_2"),
            at("monday_hour_2"),
            at("monday_temp_9")
        ],
        [json!("20.0"), json!("NaN"), json!("NaN")]
    );
    assert_eq!(
        state(raw_dp(103, &[24, 12, 31, 8, 30, 34, 1, 5])),
        json!({
            "away_preset_year": 24, "away_preset_month": 12, "away_preset_day": 31,
            "away_preset_hour": 8, "away_preset_minute": 30,
            "away_preset_temperature": "17.0", "away_preset_days": 261,
        })
    );

    let def = (&*def, &dev);
    let sent = |key, value| steps(&set(&reg, def, key, value).unwrap());
    // no stored setpoint yet
    assert_eq!(
        sent("system_mode", json!("heat")),
        [json!([2, 4, 0, 1, 1]), json!([16, 2, 0, 4, 0, 0, 0, 43])]
    );
    convert(&reg, def.0, &dev, report(json!([value_dp(16, 40)])));
    assert_eq!(
        sent("preset", json!("manual")),
        [json!([2, 4, 0, 1, 1]), json!([16, 2, 0, 4, 0, 0, 0, 40])]
    );
    assert_eq!(
        sent("preset", json!("boost")),
        [json!([2, 4, 0, 1, 1]), json!([16, 2, 0, 4, 0, 0, 0, 60])]
    );
    // an unknown preset is 0
    assert_eq!(sent("preset", json!("x")), [json!([2, 4, 0, 1, 0])]);
    assert_eq!(
        sent("system_mode", json!("off")),
        [json!([2, 4, 0, 1, 1]), json!([16, 2, 0, 4, 0, 0, 0, 0])]
    );
}

#[test]
fn zs_thermostat_set() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_chyvmhay");
    let def = (&*def, &dev);
    let sent = |key, value| request(&set(&reg, def, key, value).unwrap()).1;
    // within 1..=59 half degrees
    assert_eq!(
        sent("current_heating_setpoint", json!(35)),
        [16, 2, 0, 4, 0, 0, 0, 59]
    );
    assert_eq!(
        sent("detectwindow_temperature", json!(0)),
        [116, 2, 0, 4, 0, 0, 0, 1]
    );
    assert_eq!(
        sent("eco_temperature", json!(17)),
        [102, 2, 0, 4, 0, 0, 0, 34]
    );
    assert_eq!(
        sent("local_temperature_calibration", json!(-1.5)),
        [104, 2, 0, 4, 255, 255, 255, 241]
    );
    // the state fills what the value leaves out; out of range values are replaced
    let r = set_with_state(
        &reg,
        def,
        "away_setting",
        json!({"away_preset_year": 24, "away_preset_temperature": 30}),
        json!({"away_preset_month": 5}),
    );
    assert_eq!(
        request(&r.unwrap()).1,
        [103, 0, 0, 8, 24, 5, 1, 0, 0, 34, 0, 1]
    );
    let r = set(
        &reg,
        def,
        "monday",
        json!({"monday_temp_1": 21, "monday_hour_1": 6, "monday_minute_1": 30}),
    );
    assert_eq!(
        request(&r.unwrap()).1,
        [
            109, 0, 0, 18, 1, 42, 26, 34, 1, 34, 1, 34, 1, 34, 1, 34, 1, 34, 1, 34, 1, 34
        ]
    );
}

/// BRT-100-TRV: the calibration moves the stale local temperature; 12 schedule entries.
#[test]
fn moes_s_thermostat() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_b6wax7g0");
    let state = |dp| convert(&reg, &def, &dev, report(json!([dp])));
    assert_eq!(
        state(enum_dp(1, 2)),
        json!({"preset": "temporary_manual", "system_mode": "heat"})
    );
    assert_eq!(state(enum_dp(1, 7)), json!({"system_mode": "heat"}));
    assert_eq!(
        state(bool_dp(7, true)),
        json!({"running_state": "idle", "valve_state": "CLOSED"})
    );
    assert_eq!(state(value_dp(3, 215)), json!({"local_temperature": 21.5}));
    assert_eq!(
        convert_in(
            &reg,
            &def,
            &dev,
            json!({"local_temperature": 20, "local_temperature_calibration": 1}),
            report(json!([value_dp(105, 3)]))
        ),
        json!({"local_temperature_calibration": 3, "local_temperature": 22})
    );
    let mut schedule = [6, 0, 40].repeat(12);
    schedule[3..6].copy_from_slice(&[22, 5, 35]);
    let text = |second: &str| {
        let mut items = ["06:00/20°C"; 12];
        items[1] = second;
        items.join("  ")
    };
    assert_eq!(
        state(raw_dp(101, &schedule)),
        json!({"programming_mode": text("22:05/17.5°C")})
    );

    let def = (&*def, &dev);
    let sent = |key, value| request(&set(&reg, def, key, value).unwrap()).1;
    let err = |key, value| set(&reg, def, key, value).unwrap_err().to_string();
    let mut payload = vec![101, 0, 0, 36];
    payload.extend([6, 0, 40].repeat(12));
    payload[7..10].copy_from_slice(&[22, 5, 34]);
    assert_eq!(sent("programming_mode", json!(text("22:05/17°C"))), payload);
    assert_eq!(
        err("programming_mode", json!("06:00/20°C")),
        "Cannot read properties of undefined (reading 'split')"
    );
    assert_eq!(
        err("programming_mode", json!(5)),
        "Value is not a string, got number (5)"
    );
    assert_eq!(sent("preset", json!("holiday")), [1, 4, 0, 1, 3]);
    assert_eq!(sent("preset", json!("x")), [1, 4, 0, 1, 0]);
    assert_eq!(
        sent("local_temperature_calibration", json!(-2)),
        [105, 2, 0, 4, 255, 255, 255, 254]
    );
    // nothing sent, the state says heat
    let r = set(&reg, def, "system_mode", json!("off")).unwrap();
    assert!(r.actions.is_empty());
    assert_eq!(Json::Object(r.state), json!({"system_mode": "heat"}));
}

/// R7067: every datapoint; the modes set a fixed setpoint, the schedules only log.
#[test]
fn woox_thermostat() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_wnvhlcgl");
    let state = |dps| convert(&reg, &def, &dev, report(dps));
    assert_eq!(
        state(json!([enum_dp(2, 2), value_dp(16, 43), value_dp(34, 20)])),
        json!({
            "system_mode": "auto", "away_mode": "ON", "current_heating_setpoint": 21.5,
            "manual_heating_setpoint": 21.5, "battery": 20, "battery_low": 1,
        })
    );
    assert_eq!(
        state(json!([enum_dp(2, 5)])),
        json!({"system_mode": "off", "away_mode": "OFF"})
    );
    assert_eq!(
        state(json!([raw_dp(109, &[6, 0, 40]), raw_dp(107, &[1])])),
        json!({"monday_schedule": "6,0,40", "window_detection": "OPEN"})
    );

    let def = (&*def, &dev);
    let r = set(&reg, def, "system_mode", json!("heat")).unwrap();
    assert_eq!(
        steps(&r),
        [json!([2, 4, 0, 1, 1]), json!([119, 2, 0, 4, 0, 0, 0, 170])]
    );
    assert_eq!(
        Json::Object(r.state),
        json!({"current_heating_setpoint": 17})
    );
    let r = set(&reg, def, "away_mode", json!("ON")).unwrap();
    assert_eq!(steps(&r), [json!([2, 4, 0, 1, 2])]);
    assert_eq!(
        Json::Object(r.state),
        json!({"current_heating_setpoint": 0})
    );
    // a negative calibration from 4096, in tenths: 40950
    let r = set(&reg, def, "local_temperature_calibration", json!(-1)).unwrap();
    assert_eq!(request(&r).1, [104, 2, 0, 4, 0, 0, 159, 246]);
    let r = set(&reg, def, "monday_schedule", json!("x")).unwrap();
    assert!(r.actions.is_empty());
}

/// X5H-GB-B: a 16-bit negative temperature (one too high, as in herdsman), the stored
/// brightness and setpoint, the factory reset timer.
#[test]
fn x5h_thermostat_reports() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_2ekuz3dz");
    let state = |dp| convert(&reg, &def, &dev, report(json!([dp])));
    assert_eq!(
        state(value_dp(24, 0xffec)),
        json!({"local_temperature": -1.9})
    );
    // out of range: the last level, else low
    assert_eq!(state(enum_dp(104, 90)), json!({"brightness_state": "low"}));
    assert_eq!(
        state(enum_dp(104, 2)),
        json!({"brightness_state": "medium"})
    );
    assert_eq!(
        state(enum_dp(104, 90)),
        json!({"brightness_state": "medium"})
    );
    let mut schedule = [6, 0, 0, 200].repeat(8);
    schedule[4..8].copy_from_slice(&[22, 30, 0, 215]);
    assert_eq!(
        state(raw_dp(30, &schedule)),
        json!({"schedule": "06:00/20 22:30/21.5 06:00/20 06:00/20 06:00/20 06:00/20 06:00/20 06:00/20"})
    );
    assert_eq!(state(bool_dp(39, true)), json!({"factory_reset": "ON"}));

    let empty = Payload::new();
    let dev_arc = &Arc::new(dev.test_copy());
    let meta = tuya_meta(&reg, &def, dev_arc, &empty, None);
    let key = "factoryResetTimer_1".to_string();
    assert_eq!(
        reg.respond(&def, &report(json!([bool_dp(39, true)])), &meta.meta),
        vec![
            Action::CancelTimers { key: key.clone() },
            Action::Timer {
                key,
                ms: 60_000,
                action: Box::new(Action::PublishState(Payload::from_iter([(
                    "factory_reset".into(),
                    json!("OFF")
                )]))),
            }
        ]
    );
    assert!(
        reg.respond(&def, &report(json!([bool_dp(39, false)])), &meta.meta)
            .is_empty()
    );

    // the ceiling, then the stored setpoint again
    state(value_dp(16, 215));
    let r = set(&reg, (&*def, &dev), "upper_temp", json!(40)).unwrap();
    assert_eq!(
        steps(&r),
        [
            json!([19, 2, 0, 4, 0, 0, 0, 40]),
            json!({"wait": 500}),
            json!([16, 2, 0, 4, 0, 0, 0, 215])
        ]
    );
}

#[test]
fn x5h_thermostat_set() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_2ekuz3dz");
    let def = (&*def, &dev);
    let sent = |key, value| request(&set(&reg, def, key, value).unwrap()).1;
    let err = |key, value| set(&reg, def, key, value).unwrap_err().to_string();
    assert_eq!(
        err("current_heating_setpoint", json!(70)),
        "Unsupported value: 70"
    );
    assert_eq!(
        err("upper_temp", json!(30)),
        "Supported values are in range [35, 95]"
    );
    assert_eq!(
        sent("deadzone_temperature", json!(1.5)),
        [101, 2, 0, 4, 0, 0, 0, 15]
    );
    assert_eq!(
        sent("local_temperature_calibration", json!(-1)),
        [27, 2, 0, 4, 255, 255, 255, 246]
    );
    assert_eq!(sent("preset", json!("Program")), [2, 4, 0, 1, 1]);
    assert_eq!(
        err("preset", json!("x")),
        "'x' not allowed, choose between: manual,program"
    );
    // a week format, else the value itself
    assert_eq!(sent("week", json!("6+1")), [31, 4, 0, 1, 1]);
    assert_eq!(sent("week", json!(2)), [31, 4, 0, 1, 2]);
    let text = "06:00/20 22:30/21.5 06:00/20 06:00/20 06:00/20 06:00/20 06:00/20 06:00/20";
    let mut payload = vec![30, 0, 0, 32];
    payload.extend([6, 0, 0, 200].repeat(8));
    payload[8..12].copy_from_slice(&[22, 30, 0, 215]);
    assert_eq!(sent("schedule", json!(text)), payload);
    assert_eq!(
        err("schedule", json!("06:00/61")),
        "Invalid hour, minute or temperature of: 06:00/61"
    );
}

/// HY08WE: half day schedules; lookups of an unknown name send 0.
#[test]
fn hy_thermostat() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_znzs7yaw");
    let state = |dp| convert(&reg, &def, &dev, report(json!([dp])));
    assert_eq!(
        state(raw_dp(119, &[5, 9, 12, 8, 0, 15, 10, 0, 15])),
        json!({
            "workdays": [
                {"hour": 5, "minute": 9, "temperature": 12},
                {"hour": 8, "minute": 0, "temperature": 15},
                {"hour": 10, "minute": 0, "temperature": 15},
            ],
            "range": "am",
        })
    );
    assert_eq!(
        state(raw_dp(122, &[13, 30, 15])),
        json!({
            "holidays": [{"hour": 13, "minute": 30, "temperature": 15}, {}, {}],
            "range": "pm",
        })
    );
    assert_eq!(
        state(value_dp(126, 215)),
        json!({"current_heating_setpoint": "21.5"})
    );
    assert_eq!(state(enum_dp(128, 2)), json!({"system_mode": "away"}));
    assert_eq!(state(enum_dp(118, 1)), json!({"week": "6+1"}));
    assert_eq!(state(value_dp(130, 1)), json!({"alarm": true}));

    let def = (&*def, &dev);
    let sent = |key, value| request(&set(&reg, def, key, value).unwrap()).1;
    assert_eq!(sent("system_mode", json!("auto")), [128, 4, 0, 1, 1]);
    assert_eq!(sent("sensor_type", json!("x")), [116, 4, 0, 1, 0]);
    assert_eq!(
        sent("local_temperature_calibration", json!(-1.5)),
        [109, 2, 0, 4, 255, 255, 255, 241]
    );
    assert_eq!(sent("hysteresis", json!(0.5)), [110, 2, 0, 4, 0, 0, 0, 5]);
    assert_eq!(sent("week", json!("7")), [118, 4, 0, 1, 2]);
}
