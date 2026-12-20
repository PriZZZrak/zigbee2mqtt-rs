use serde_json::{Value as Json, json};

use super::*;

fn report_at(cluster: &str, msg_type: &str, endpoint: u8, data: Json) -> ZclMessage {
    ZclMessage {
        endpoint,
        ..msg(cluster, msg_type, data)
    }
}

fn write_endpoint(a: &Action) -> Option<u8> {
    match a {
        Action::Zcl(ZclAction::Write { endpoint, .. }) => *endpoint,
        other => panic!("not a write: {other:?}"),
    }
}

fn read_of(a: &Action) -> (&str, &[String], Option<u16>, Option<u8>) {
    match a {
        Action::Zcl(ZclAction::Read {
            cluster,
            attributes,
            manufacturer_code,
            endpoint,
            ..
        }) => (
            cluster.as_str(),
            attributes.as_slice(),
            *manufacturer_code,
            *endpoint,
        ),
        other => panic!("not a read: {other:?}"),
    }
}

fn single_def(reg: &Registry) -> (DeviceRecord, Arc<Definition>) {
    let dev = device("L101Ze.v2");
    let def = def_of(reg, &dev, "L101Ze.v2");
    (dev, def)
}

fn set(
    reg: &Registry,
    def: &Definition,
    dev: &DeviceRecord,
    key: &str,
    value: Json,
) -> anyhow::Result<SetResult> {
    set_with(reg, def, dev, json!({}), json!({ key: value }), key)
}

#[test]
fn single_thermostat_vendor_attributes() {
    let reg = registry();
    let (dev, def) = single_def(&reg);
    let vendor = |data: Json| {
        convert(
            &reg,
            &def,
            &dev,
            msg("hvacThermostat", "attributeReport", data),
        )
    };
    assert_eq!(
        vendor(json!({"65280": 3, "65281": 15, "65282": 246, "65285": 2})),
        json!({"sensor_type": "10.0K", "hysteresis": 1.5, "correction": -1, "fault_reason": "Overload"})
    );
    assert_eq!(
        vendor(json!({"65280": 99, "65282": 156, "65285": 99})),
        json!({"sensor_type": "99", "correction": -10, "fault_reason": "99"})
    );
}

#[test]
fn single_action_and_contact() {
    let reg = registry();
    let (dev, def) = single_def(&reg);
    let action = |code: u8| {
        convert(
            &reg,
            &def,
            &dev,
            msg(
                "genMultistateInput",
                "attributeReport",
                json!({"presentValue": code}),
            ),
        )
    };
    assert_eq!(action(1), json!({"action": "single"}));
    assert_eq!(action(4), json!({"action": "press"}));
    assert_eq!(action(5), json!({"action": "release"}));
    assert_eq!(action(6), json!({}));
    let contact = |v: u8| {
        convert(
            &reg,
            &def,
            &dev,
            msg("genBinaryInput", "readResponse", json!({"presentValue": v})),
        )
    };
    assert_eq!(contact(1), json!({"contact": true}));
    assert_eq!(contact(0), json!({"contact": false}));
    assert_eq!(
        convert(
            &reg,
            &def,
            &dev,
            msg("genBinaryInput", "attributeReport", json!({}))
        ),
        json!({})
    );
}

#[test]
fn single_metering_and_faults() {
    let reg = registry();
    let (dev, def) = single_def(&reg);
    let mask = 0x15;
    assert_eq!(
        convert(
            &reg,
            &def,
            &dev,
            msg(
                "haElectricalMeasurement",
                "attributeReport",
                json!({"rmsCurrent": 1500, "apparentPower": 230, "acAlarmsMask": mask}),
            ),
        ),
        json!({
            "current": 1.5, "power": 230, "fault_mask": mask,
            "fault_heating_while_off": "ON", "fault_heater_open": "OFF",
            "fault_overcurrent": "ON", "fault_element_degraded": "OFF",
            "fault_sensor": "ON", "fault_current_invalid": "OFF",
            "fault_overload_trip": "OFF",
        })
    );
    // the JS source looked the attributes up by ID; zigbee-herdsman decodes them to names
    assert_eq!(
        convert(
            &reg,
            &def,
            &dev,
            msg(
                "haElectricalMeasurement",
                "readResponse",
                json!({"1288": 500, "1295": 12, "2048": 0}),
            ),
        ),
        json!({
            "current": 0.5, "power": 12, "fault_mask": 0,
            "fault_heating_while_off": "OFF", "fault_heater_open": "OFF",
            "fault_overcurrent": "OFF", "fault_element_degraded": "OFF",
            "fault_sensor": "OFF", "fault_current_invalid": "OFF",
            "fault_overload_trip": "OFF",
        })
    );
}

#[test]
fn single_energy() {
    let reg = registry();
    let (dev, def) = single_def(&reg);
    let energy = |v: Json| {
        convert(
            &reg,
            &def,
            &dev,
            msg(
                "seMetering",
                "attributeReport",
                json!({"currentSummDelivered": v}),
            ),
        )
    };
    assert_eq!(energy(json!(17705)), json!({"energy": 17.7}));
    assert_eq!(energy(json!([1, 1000])), json!({"energy": 4294968.3}));
    assert_eq!(
        convert(
            &reg,
            &def,
            &dev,
            msg("seMetering", "attributeReport", json!({}))
        ),
        json!({})
    );
}

#[test]
fn single_sensor_type_setter() {
    let reg = registry();
    let (dev, def) = single_def(&reg);
    let r = set(&reg, &def, &dev, "sensor_type", json!("10.0K")).unwrap();
    assert_eq!(
        write_of(&r.actions[0]),
        (
            "hvacThermostat",
            &("65280".into(), Some(0x30), json!(3)),
            Some(30583)
        )
    );
    assert_eq!(Json::Object(r.state), json!({"sensor_type": "10.0K"}));
    let e = set(&reg, &def, &dev, "sensor_type", json!("bad"))
        .unwrap_err()
        .to_string();
    assert!(
        e.contains(
            "sensor_type: bad not one of 3.3K,5.0K,6.8K,10.0K,12.0K,14.8K,15.0K,20.0K,33.0K,47.0K"
        ),
        "{e}"
    );
}

#[test]
fn single_hysteresis_and_correction_setters() {
    let reg = registry();
    let (dev, def) = single_def(&reg);
    let r = set(&reg, &def, &dev, "hysteresis", json!(1.54)).unwrap();
    assert_eq!(
        write_of(&r.actions[0]),
        (
            "hvacThermostat",
            &("65281".into(), Some(0x20), json!(15)),
            Some(30583)
        )
    );
    assert_eq!(Json::Object(r.state), json!({"hysteresis": 1.5}));
    let r = set(&reg, &def, &dev, "hysteresis", json!(0.1)).unwrap();
    assert_eq!(write_of(&r.actions[0]).1.2, json!(5));
    assert_eq!(Json::Object(r.state), json!({"hysteresis": 0.5}));
    let r = set(&reg, &def, &dev, "hysteresis", json!(9)).unwrap();
    assert_eq!(write_of(&r.actions[0]).1.2, json!(50));
    assert_eq!(Json::Object(r.state), json!({"hysteresis": 5}));

    let r = set(&reg, &def, &dev, "correction", json!(-2.04)).unwrap();
    assert_eq!(
        write_of(&r.actions[0]),
        (
            "hvacThermostat",
            &("65282".into(), Some(0x28), json!(-20)),
            Some(30583)
        )
    );
    assert_eq!(Json::Object(r.state), json!({"correction": -2}));
    let r = set(&reg, &def, &dev, "correction", json!(20)).unwrap();
    assert_eq!(write_of(&r.actions[0]).1.2, json!(100));
    assert_eq!(Json::Object(r.state), json!({"correction": 10}));
    let r = set(&reg, &def, &dev, "correction", json!(-20)).unwrap();
    assert_eq!(write_of(&r.actions[0]).1.2, json!(-100));
    assert_eq!(Json::Object(r.state), json!({"correction": -10}));
}

#[test]
fn single_recovery_setter() {
    let reg = registry();
    let (dev, def) = single_def(&reg);
    let r = set(&reg, &def, &dev, "recovery", json!("ON")).unwrap();
    assert_eq!(
        write_of(&r.actions[0]),
        (
            "hvacUserInterfaceCfg",
            &("18689".into(), Some(0x30), json!(1)),
            Some(30583)
        )
    );
    assert_eq!(write_endpoint(&r.actions[0]), Some(1));
    assert_eq!(Json::Object(r.state), json!({"recovery": "OFF"}));
    let r = set(&reg, &def, &dev, "recovery", json!(false)).unwrap();
    assert!(r.actions.is_empty());
    assert_eq!(Json::Object(r.state), json!({"recovery": "OFF"}));
}

#[test]
fn single_get_reads() {
    let reg = registry();
    let (dev, def) = single_def(&reg);
    let dev_for_get = Arc::new(dev.test_copy());
    let meta = Meta::new(&def, &dev_for_get, reg.store(), &EMPTY, &EMPTY).for_set(&EMPTY);
    let reads = reg.convert_get(&def, "sensor_type", &meta).unwrap();
    assert_eq!(
        read_of(&reads[0]),
        (
            "hvacThermostat",
            &["65280".to_string()][..],
            Some(30583),
            None
        )
    );
    let reads = reg.convert_get(&def, "hysteresis", &meta).unwrap();
    assert_eq!(read_of(&reads[0]).1, &["65281".to_string()][..]);
    let reads = reg.convert_get(&def, "correction", &meta).unwrap();
    assert_eq!(read_of(&reads[0]).1, &["65282".to_string()][..]);
}

#[test]
fn multi_endpoint_thermostat_and_metering() {
    let reg = registry();
    let dev = with_endpoints("L101Ze.v2-TT", &[1, 2]);
    let def = def_of(&reg, &dev, "L101Ze.v2-TT");
    assert_eq!(
        convert(
            &reg,
            &def,
            &dev,
            report_at(
                "hvacThermostat",
                "attributeReport",
                2,
                json!({"65280": 3, "65281": 15, "65282": 246, "65285": 2}),
            ),
        ),
        json!({"sensor_type_l2": "10.0K", "hysteresis_l2": 1.5, "correction_l2": -1, "fault_reason_l2": "Overload"})
    );
    assert_eq!(
        convert(
            &reg,
            &def,
            &dev,
            report_at(
                "haElectricalMeasurement",
                "attributeReport",
                1,
                json!({"rmsCurrent": 1500, "apparentPower": 230, "acAlarmsMask": 1}),
            ),
        ),
        json!({
            "current_l1": 1.5, "power_l1": 230, "fault_mask_l1": 1,
            "fault_heating_while_off_l1": "ON", "fault_heater_open_l1": "OFF",
            "fault_overcurrent_l1": "OFF", "fault_element_degraded_l1": "OFF",
            "fault_sensor_l1": "OFF", "fault_current_invalid_l1": "OFF",
            "fault_overload_trip_l1": "OFF",
        })
    );
}

#[test]
fn multi_endpoint_energy_and_contacts() {
    let reg = registry();
    let dev = with_endpoints("L101Ze.v2-TT", &[1, 2]);
    let def = def_of(&reg, &dev, "L101Ze.v2-TT");
    assert_eq!(
        convert(
            &reg,
            &def,
            &dev,
            report_at(
                "seMetering",
                "attributeReport",
                2,
                json!({"currentSummDelivered": [1, 1000]})
            ),
        ),
        json!({"energy_l2": 4294968.3})
    );
    assert_eq!(
        convert(
            &reg,
            &def,
            &dev,
            report_at(
                "genMultistateInput",
                "attributeReport",
                1,
                json!({"presentValue": 1})
            ),
        ),
        json!({"action": "single_l1"})
    );
    assert_eq!(
        convert(
            &reg,
            &def,
            &dev,
            report_at(
                "genBinaryInput",
                "attributeReport",
                2,
                json!({"presentValue": 1})
            ),
        ),
        json!({"contact_l2": true})
    );
}

#[test]
fn multi_endpoint_actions_and_contacts() {
    let reg = registry();
    let s = with_endpoints("L101Ze.v2-S", &[1, 3]);
    let s_def = def_of(&reg, &s, "L101Ze.v2-S");
    assert_eq!(
        convert(
            &reg,
            &s_def,
            &s,
            report_at(
                "genMultistateInput",
                "attributeReport",
                3,
                json!({"presentValue": 3})
            ),
        ),
        json!({"action": "hold_button"})
    );
    assert_eq!(
        convert(
            &reg,
            &s_def,
            &s,
            report_at(
                "genMultistateInput",
                "attributeReport",
                1,
                json!({"presentValue": 4})
            ),
        ),
        json!({"action": "press_l1"})
    );
    assert_eq!(
        convert(
            &reg,
            &s_def,
            &s,
            report_at(
                "genBinaryInput",
                "attributeReport",
                3,
                json!({"presentValue": 1})
            ),
        ),
        json!({"contact_button": true})
    );
    assert_eq!(
        convert(
            &reg,
            &s_def,
            &s,
            report_at(
                "genBinaryInput",
                "readResponse",
                1,
                json!({"presentValue": 0})
            ),
        ),
        json!({"contact_l1": false})
    );
}

#[test]
fn multi_endpoint_switch_config() {
    let reg = registry();
    let s = with_endpoints("L101Ze.v2-S", &[1, 3]);
    let s_def = def_of(&reg, &s, "L101Ze.v2-S");
    assert_eq!(
        convert(
            &reg,
            &s_def,
            &s,
            report_at(
                "genOnOffSwitchCfg",
                "attributeReport",
                1,
                json!({"switchType": 2, "65296": 1}),
            ),
        ),
        json!({"switch_type_l1": "Toggle switch", "decoupled_l1": "ON"})
    );
}

#[test]
fn multi_endpoint_set_routes() {
    let reg = registry();
    let dev = with_endpoints("L101Ze.v2-TT", &[1, 2]);
    let def = def_of(&reg, &dev, "L101Ze.v2-TT");
    let (actions, state) =
        set_routed(&reg, &def, &dev, None, "sensor_type_l2", json!("5.0K")).unwrap();
    assert_eq!(
        write_of(&actions[0]),
        (
            "hvacThermostat",
            &("65280".into(), Some(0x30), json!(1)),
            Some(30583)
        )
    );
    assert_eq!(write_endpoint(&actions[0]), Some(2));
    assert_eq!(state, data(json!({"sensor_type_l2": "5.0K"})));

    let s = with_endpoints("L101Ze.v2-S", &[1, 3]);
    let s_def = def_of(&reg, &s, "L101Ze.v2-S");
    let (actions, state) = set_routed(&reg, &s_def, &s, None, "decoupled_l1", json!("on")).unwrap();
    assert_eq!(
        write_of(&actions[0]),
        (
            "genOnOffSwitchCfg",
            &("65296".into(), Some(0x10), json!(true)),
            Some(30583)
        )
    );
    assert_eq!(write_endpoint(&actions[0]), Some(1));
    assert_eq!(state, data(json!({"decoupled_l1": "ON"})));
}

#[test]
fn switch_type_setter() {
    let reg = registry();
    let s = with_endpoints("L101Ze.v2-S", &[1, 3]);
    let s_def = def_of(&reg, &s, "L101Ze.v2-S");
    let (actions, state) =
        set_routed(&reg, &s_def, &s, None, "switch_type_l1", json!("Button")).unwrap();
    assert_eq!(
        write_of(&actions[0]),
        (
            "genOnOffSwitchCfg",
            &("switchType".into(), Some(0x30), json!(0)),
            None
        )
    );
    assert_eq!(write_endpoint(&actions[0]), Some(1));
    assert_eq!(state, data(json!({"switch_type_l1": "Button"})));
    let e = set(&reg, &s_def, &s, "switch_type", json!("bad"))
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("switch_type: bad not one of Button,Switch,Toggle switch"),
        "{e}"
    );
}
