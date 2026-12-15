//! Thermostats, chargers and air quality monitors whose scripts read the state, the store or
//! the clock: Namron 4566702 (Edge thermostat), Futurehome Charge, Heiman HS2AQ-EM /
//! HS2AQ-EF-3.0. Expected values follow their herdsman-converters 26.139.0 converters.

use serde_json::{Value as Json, json};

use super::stateful_buttons::{def_dev, run};
use super::*;

fn edge(reg: &Registry) -> (Arc<Definition>, DeviceRecord) {
    def_dev(reg, "4566702", "Namron", "4566702")
}

/// The manufacturer attributes by ID: faults, dates, the clock, and the mode they add up to.
#[test]
fn edge_thermostat_manufacturer_attributes() {
    let reg = registry();
    let (def, dev) = edge(&reg);
    let report = |state: Json, data: Json| {
        convert_in(
            &reg,
            &def,
            &dev,
            state,
            msg("hvacThermostat", "attributeReport", data),
        )
    };
    assert_eq!(
        report(
            json!({}),
            json!({"32769": 1, "32774": 0x21, "32800": 20609, "32803": 8, "32779": 1_781_000_000, "32787": 1650})
        ),
        json!({"frost": "ON", "fault": "er0,external_sensor_error", "vacation_start": "2026-06-05",
               "countdown_set": 40, "clock_last_synced": "2026-06-09 10:13:20", "holiday_temp_set": 16.5,
               "thermostat_mode": "frost"})
    );
    // the state and the message's programingOperMode decide the mode
    assert_eq!(
        report(
            json!({"frost": "OFF", "vacation_mode": "OFF", "sensor_mode": "air"}),
            json!({"programingOperMode": 5, "runningState": 258, "localTemp": 2150, "32774": 0, "32800": 0})
        ),
        json!({"programming_operation_mode": "eco", "running_state": "cool", "local_temperature": 21.5,
               "fault": "none", "vacation_start": null, "thermostat_mode": "eco"})
    );
    // in Fahrenheit mode the °F values (x100) are the setpoint and temperature
    assert_eq!(
        report(
            json!({"temperature_display_mode": "fahrenheit"}),
            json!({"32786": 7070, "32785": 7700})
        ),
        json!({"local_temperature": 21.5, "occupied_heating_setpoint": 25, "thermostat_mode": "manual"})
    );
}

/// The device asks for the time with 0x800a: it gets its local time, the flag cleared, both
/// read back; the week program is formatted from the 32 bytes of the private cluster.
#[test]
fn edge_thermostat_time_request_and_week_program() {
    let reg = registry();
    let (def, dev) = edge(&reg);
    let m = msg("hvacThermostat", "attributeReport", json!({"32778": 1}));
    let (state, actions) = run(&reg, (&def, &dev), json!({}), &m);
    assert_eq!(
        state,
        json!({"auto_time_sync_pending": "ON", "thermostat_mode": "manual"})
    );
    let [Action::Try { actions, fallback }] = actions.as_slice() else {
        panic!("one attempt: {actions:?}");
    };
    assert!(fallback.is_empty());
    let (_, (attribute, data_type, time), _) = write_of(&actions[0]);
    assert_eq!((attribute.as_str(), *data_type), ("32779", Some(0x23)));
    assert!(time.as_f64().unwrap() > 1.7e9);
    assert_eq!(
        write_of(&actions[1]).1,
        &("32778".into(), Some(0x10), json!(0))
    );
    assert_eq!(actions.len(), 3);

    let mut program = serde_json::Map::new();
    let bytes = [
        6, 30, 0, 210, 8, 0, 0, 160, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 7, 5, 0x10,
        215,
    ];
    for i in 0..32 {
        program.insert(format!("p{i}"), json!(bytes.get(i).copied().unwrap_or(0)));
    }
    let schedule = convert(
        &reg,
        &def,
        &dev,
        msg(
            "namronEdgeWeekProgram",
            "commandWeekProgram",
            Json::Object(program),
        ),
    );
    assert_eq!(
        schedule,
        json!({"week_program_schedule": "Work days: 06:30 21, 08:00 16, 00:00 0, 00:00 0, 00:00 0, 00:00 0 | Days off: 07:05 21.5, 00:00 0"})
    );
}

/// The manufacturer settings are read before they are written; dates and the countdown are
/// checked as herdsman does.
#[test]
fn edge_thermostat_settings() {
    let reg = registry();
    let (def, dev) = edge(&reg);
    let set = |state: Json, key: &str, value: Json| {
        set_with(&reg, &def, &dev, state, json!({ key: value }), key)
    };
    let r = set(json!({}), "vacation_start", json!("2026-06-05")).unwrap();
    assert_eq!(
        Json::Object(r.state),
        json!({"vacation_start": "2026-06-05"})
    );
    assert!(matches!(&r.actions[0], Action::Optional(_)));
    assert_eq!(
        write_of(&r.actions[1]).1,
        &("32800".into(), Some(0x23), json!(20609))
    );
    for bad in ["2026-6-5", "2026-02-30", "2026-13-01", "0020-06-05"] {
        let e = set(json!({}), "vacation_start", json!(bad))
            .unwrap_err()
            .to_string();
        assert!(
            e.contains(&format!("Invalid date: {bad}. Use YYYY-MM-DD format")),
            "{e}"
        );
    }
    let r = set(json!({}), "countdown_set", json!(40)).unwrap();
    assert_eq!(
        write_of(&r.actions[1]).1,
        &("32803".into(), Some(0x30), json!(8))
    );
    for (state, value, error) in [
        (
            json!({}),
            json!(42),
            "countdown_set must be a multiple of 5, between 0 and 120 (minutes)",
        ),
        (
            json!({"system_mode": "cool"}),
            json!(40),
            "Cannot set the countdown timer while in cooling mode",
        ),
    ] {
        assert!(
            set(state, "countdown_set", value)
                .unwrap_err()
                .to_string()
                .contains(error)
        );
    }
    let r = set(json!({}), "holiday_temp_set", json!(20)).unwrap();
    assert_eq!(
        write_of(&r.actions[0]).1,
        &("32787".into(), Some(0x29), json!(2000))
    );
    assert_eq!(
        write_of(&r.actions[1]).1,
        &("32795".into(), Some(0x29), json!(6800))
    );
    let e = set(
        json!({"sensor_mode": "regulator"}),
        "system_mode",
        json!("cool"),
    )
    .unwrap_err();
    assert!(
        e.to_string()
            .contains("Cannot switch to cooling while in regulator mode")
    );
    // eco: the vacation mode is cleared first, then the device's own command
    let r = set(json!({}), "programming_operation_mode", json!("eco")).unwrap();
    assert!(matches!(&r.actions[0], Action::Try { .. }));
    assert_eq!(
        r.actions[1],
        Action::Zcl(ZclAction::named_command(
            "hvacThermostat",
            "setEco",
            json!({"ecoMode": true})
        ))
    );
}

fn charge(reg: &Registry) -> (Arc<Definition>, DeviceRecord) {
    def_dev(reg, "Charge", "Futurehome", "Charge")
}

/// A status report starts and ends charging and plug sessions at the local time; the session
/// values not in the message come from the state.
#[test]
fn charge_sessions() {
    let reg = registry();
    let (def, dev) = charge(&reg);
    let status = |state: Json, status: i64| {
        let m = msg(
            "haApplianceControl",
            "attributeReport",
            json!({ "status": status }),
        );
        convert_in(&reg, &def, &dev, state, m)
    };
    let started = status(json!({}), 2);
    assert_eq!(
        (
            &started["status"],
            &started["is_charging"],
            &started["is_plug_connected"]
        ),
        (&json!("plugged_in_charging"), &json!(true), &json!(true))
    );
    let at = started["charging_start_datetime"].as_str().unwrap();
    assert_eq!((at.len(), &at[10..11]), (25, "T"), "{at}");
    assert_eq!(started["connected_start_datetime"], json!(at));
    assert_eq!(
        (
            &started["charging_end_datetime"],
            &started["connected_end_datetime"]
        ),
        (&Json::Null, &Json::Null)
    );
    // NaN without the meter values
    assert_eq!(
        (&started["session_energy"], &started["charging_duration"]),
        (&Json::Null, &Json::Null)
    );
    let paused = status(json!({"is_charging": true, "is_plug_connected": true}), 3);
    assert!(paused["charging_end_datetime"].is_string());
    assert!(paused.get("connected_start_datetime").is_none());

    let m = msg(
        "haApplianceControl",
        "attributeReport",
        json!({"energyMeterStart": 10000, "energyMeterNow": 12345, "chargingSessionEndTime": 500}),
    );
    let state = json!({"charging_session_start_time": 100});
    assert_eq!(
        convert_in(&reg, &def, &dev, state, m),
        json!({"energy_meter_start": 10, "energy_meter_now": 12.345, "session_energy": 2.345,
               "charging_session_start_time": 100, "charing_session_end_time": 500, "charging_duration": 400})
    );
}

/// The charging buttons send the command and a signalState whose failure is ignored; the
/// plug only unlocks.
#[test]
fn charge_commands() {
    let reg = registry();
    let (def, dev) = charge(&reg);
    let set =
        |key: &str, value: Json| set_with(&reg, &def, &dev, json!({}), json!({ key: value }), key);
    let r = set("charging_pause", json!("pause")).expect("pause");
    assert_eq!(
        r.actions,
        [
            Action::Zcl(ZclAction::named_command(
                "haApplianceControl",
                "executionOfCommand",
                json!({"commandId": 3})
            )),
            Action::Optional(Box::new(Action::Zcl(ZclAction::named_command(
                "haApplianceControl",
                "signalState",
                json!({})
            )))),
        ]
    );
    let r = set("state", json!({"state": "unlock"})).unwrap();
    assert_eq!(
        r.actions,
        [Action::Zcl(ZclAction::named_command(
            "closuresDoorLock",
            "unlockDoor",
            json!({"pincodevalue": []})
        ))]
    );
    for (value, shown) in [(json!("lock"), "LOCK"), (json!(5), "null")] {
        let e = set("state", value).unwrap_err().to_string();
        assert!(
            e.contains(&format!("'{shown}' not allowed, choose between: UNLOCK")),
            "{e}"
        );
    }
}

/// configure writes genTime when it runs: UTC seconds since 2000, time master and synchronised,
/// the zone's offset.
#[test]
fn hs2aq_writes_the_time_at_configure() {
    let reg = registry();
    let (def, dev) = def_dev(&reg, "HS2AQ-EM", "HEIMAN", "HS2AQ-EM");
    let step = def.configure.last().expect("the time");
    let actions = device_actions(&reg, &def, &dev, &Payload::new(), step);
    let Action::Zcl(ZclAction::Write {
        cluster,
        attributes,
        ..
    }) = &actions[0]
    else {
        panic!("a write: {actions:?}");
    };
    assert_eq!(cluster, "genTime");
    let names: Vec<_> = attributes
        .iter()
        .map(|(n, t, _)| (n.as_str(), *t))
        .collect();
    assert_eq!(
        names,
        [("timeStatus", None), ("time", None), ("timeZone", None)]
    );
    assert_eq!(attributes[0].2, json!(3));
    let since_2000 = attributes[1].2.as_f64().unwrap();
    assert!(since_2000 > 8.3e8, "{since_2000}");

    let (def, _) = def_dev(&reg, "HS2AQ-EF-3.0", "HEIMAN", "HS2AQ-EF-3.0");
    let pm25 = flat_configure(&def)
        .into_iter()
        .find(|a| matches!(a, Action::Zcl(ZclAction::ConfigureReporting { cluster, .. }) if cluster == "pm25Measurement"))
        .expect("the PM2.5 reporting");
    assert!(matches!(
        pm25,
        Action::Zcl(ZclAction::ConfigureReporting { attribute, data_type: Some(0x21), .. }) if attribute == "0"
    ));
}
