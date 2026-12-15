//! Sensors whose scripts keep state between messages or answer the device: FireAngel
//! ZBCO-AE-10X-EUR, ShinaSystem DMS-300ZB, Bosch 8750001213 (Twinguard), Heiman HS1IRC /
//! HS2IRC. Expected values follow their herdsman-converters 26.139.0 converters.

use serde_json::{Value as Json, json};

use super::stateful_buttons::{def_dev, run};
use super::*;
use crate::{Answer, ZclOptions, encode_response};

/// The request inside an [`Action::WithOptions`], and its options.
fn with_options(a: &Action) -> (Action, ZclOptions) {
    match a {
        Action::WithOptions { options, action } => (Action::Zcl((**action).clone()), *options),
        other => panic!("no options: {other:?}"),
    }
}

/// Bosch's `manufacturerOptions`: its code (on the request) and `sendPolicy: "immediate"`.
fn bosch(a: &Action) -> Action {
    let (action, options) = with_options(a);
    assert_eq!(
        options,
        ZclOptions::send_policy(protocol::zcl::SendPolicy::Immediate)
    );
    action
}

/// A self-test (zone status bit 5 or 9) publishes `test: true`, then `test: false` 8 s after
/// the last notification.
#[test]
fn zbco_ae_10x_eur_self_test() {
    let reg = registry();
    let (def, dev) = def_dev(&reg, "Alarm_SD_Device", "Fireangel", "ZBCO-AE-10X-EUR");
    let notify = |status: i64| {
        let m = msg(
            "ssIasZone",
            "commandStatusChangeNotification",
            json!({"zonestatus": status, "extendedstatus": 0}),
        );
        run(&reg, (&def, &dev), json!({}), &m)
    };
    let (state, actions) = notify(1 << 9);
    assert_eq!(state["test"], true);
    assert_eq!(state["carbon_monoxide"], false);
    let off = Action::PublishState(data(json!({"test": false})));
    assert_eq!(
        actions,
        [
            Action::CancelTimers { key: "test".into() },
            Action::Timer {
                key: "test".into(),
                ms: 8000,
                action: Box::new(off)
            },
        ]
    );
    let (state, actions) = notify(1);
    assert_eq!(
        (state["test"].clone(), state["carbon_monoxide"].clone()),
        (json!(false), json!(true))
    );
    assert_eq!(actions, [Action::CancelTimers { key: "test".into() }]);
    // the same model ID of another manufacturer is still the W2-Module
    def_of(&reg, &tuya_device("Alarm_SD_Device", "Other"), "W2-Module");
}

#[test]
fn dms_300zb_combines_both_sensors() {
    let reg = registry();
    let dev = device("DMS-300Z");
    let def = def_of(&reg, &dev, "DMS-300ZB");
    let out = |status: i64| {
        let m = msg(
            "ssIasZone",
            "commandStatusChangeNotification",
            json!({"zonestatus": status}),
        );
        convert(&reg, &def, &dev, m)
    };
    let inside = |occupancy: i64| {
        convert(
            &reg,
            &def,
            &dev,
            msg(
                "msOccupancySensing",
                "attributeReport",
                json!({"occupancy": occupancy}),
            ),
        )
    };
    assert_eq!(
        out(1),
        json!({"occupancy_out": true, "occupancy_or": true, "occupancy_and": false})
    );
    assert_eq!(
        inside(1),
        json!({"occupancy_in": true, "occupancy_or": true, "occupancy_and": true})
    );
    assert_eq!(
        out(0),
        json!({"occupancy_out": false, "occupancy_or": true, "occupancy_and": false})
    );
    assert_eq!(
        inside(0),
        json!({"occupancy_in": false, "occupancy_or": false, "occupancy_and": false})
    );
    let r = set_with(
        &reg,
        &def,
        &dev,
        json!({}),
        json!({"occupancy_timeout": 30}),
        "occupancy_timeout",
    )
    .unwrap();
    let (cluster, attribute, manufacturer) = write_of(&r.actions[0]);
    assert_eq!((cluster, manufacturer), ("msOccupancySensing", None));
    assert_eq!(attribute, &("pirOToUDelay".into(), Some(0x21), json!(30)));
    assert_eq!(r.state, data(json!({"occupancy_timeout": 30})));
    let err = set_with(
        &reg,
        &def,
        &dev,
        json!({}),
        json!({"occupancy_timeout": "30"}),
        "occupancy_timeout",
    )
    .unwrap_err();
    assert!(err.to_string().contains("is not a number"), "{err}");
}

/// The genAlarms `alarm` (command ID 0) the Twinguard gets back: `alarmcode`, `clusterid`.
fn alarm_answer(def: &Definition, a: &Action) -> (Option<u8>, Vec<u8>) {
    match a {
        Action::Zcl(ZclAction::Response {
            cluster,
            answer:
                Answer::Command {
                    command,
                    payload,
                    tsn: None,
                },
            endpoint,
            ..
        }) => {
            assert_eq!(cluster, "genAlarms");
            let (id, bytes) =
                encode_response(&def.clusters(), cluster, 9, command, payload).unwrap();
            assert_eq!(id, 0);
            (*endpoint, bytes)
        }
        other => panic!("not an alarm: {other:?}"),
    }
}

#[test]
fn twinguard_states() {
    let reg = registry();
    let dev = device("Champion");
    let def = def_of(&reg, &dev, "8750001213");
    let conv = |cluster: &str, data: Json| {
        convert(&reg, &def, &dev, msg(cluster, "attributeReport", data))
    };
    assert_eq!(
        conv(
            "twinguardMeasurements",
            json!({"humidity": 4550, "airpurity": 20, "temperature": 2150, "illuminance": 51, "battery": 199})
        ),
        // 25.5 lux, rounded by herdsman's `illuminance_precision` default (0)
        json!({"humidity": 45.5, "aqi": 20, "eco2": 700, "temperature": 21.5, "illuminance": 26, "battery": 99.5})
    );
    // out of range humidity is dropped
    assert_eq!(
        conv("twinguardMeasurements", json!({"humidity": 10100})),
        json!({})
    );
    assert_eq!(
        conv("twinguardAlarm", json!({"alarm_status": 2097281})),
        json!({"self_test": false, "smoke": true, "siren_state": "fire"})
    );
    assert_eq!(
        conv("twinguardAlarm", json!({"alarm_status": 18874400})),
        json!({"self_test": true, "smoke": false, "siren_state": "self_test"})
    );
    // the key at the value's position: 1 is "medium", although high is 1
    assert_eq!(
        conv("twinguardSmokeDetector", json!({"sensitivity": 1})),
        json!({"sensitivity": "medium"})
    );
    assert_eq!(
        conv("twinguardOptions", json!({"pre_alarm": 1})),
        json!({"pre_alarm": "ON"})
    );
    assert_eq!(
        conv("twinguardSetup", json!({"heartbeat": 0})),
        json!({"heartbeat": "OFF"})
    );

    // a fire alarm is published and acknowledged on its endpoint; a clear one only published
    let m = msg(
        "genAlarms",
        "commandAlarm",
        json!({"alarmcode": 16, "clusterid": 0xe000}),
    );
    let (state, actions) = run(&reg, (&def, &dev), json!({}), &m);
    assert_eq!(state, json!({"siren_state": "fire"}));
    assert_eq!(
        alarm_answer(&def, &actions[0]),
        (Some(1), vec![0x10, 0x00, 0xe0])
    );
    let m = msg(
        "genAlarms",
        "commandAlarm",
        json!({"alarmcode": 20, "clusterid": 0xe000}),
    );
    assert_eq!(
        run(&reg, (&def, &dev), json!({}), &m),
        (json!({"siren_state": "clear"}), vec![])
    );
}

#[test]
fn twinguard_sets() {
    let reg = registry();
    let dev = device("Champion");
    let def = def_of(&reg, &dev, "8750001213");
    let set = |key: &str, value: Json| {
        set_with(&reg, &def, &dev, json!({}), json!({ key: value }), key).unwrap()
    };
    let r = set("sensitivity", json!("high"));
    let write = bosch(&r.actions[0]);
    let (cluster, attribute, manufacturer) = write_of(&write);
    assert_eq!(
        (cluster, manufacturer),
        ("twinguardSmokeDetector", Some(0x1209))
    );
    assert_eq!(attribute, &("sensitivity".into(), Some(0x21), json!(1)));
    assert_eq!(r.state, data(json!({"sensitivity": "high"})));

    let r = set("alarm", json!("fire"));
    assert_eq!(
        alarm_answer(&def, &r.actions[0]),
        (None, vec![0x10, 0x00, 0xe0])
    );
    assert_eq!(r.state, data(json!({"siren_state": "fire"})));
    // stop: both alarms cleared, then the burglar alarm off on endpoint 12
    let r = set("alarm", json!("stop"));
    assert_eq!(alarm_answer(&def, &r.actions[0]).1, [0x16, 0x00, 0xe0]);
    assert_eq!(alarm_answer(&def, &r.actions[1]).1, [0x14, 0x00, 0xe0]);
    assert_eq!(
        command_in(&def, &bosch(&r.actions[2])),
        ("twinguardAlarm", 1, &[0][..])
    );
    assert_eq!(r.state, data(json!({})));
    let r = set("self_test", json!(true));
    assert_eq!(
        command_in(&def, &bosch(&r.actions[0])),
        ("twinguardSmokeDetector", 0, &[][..])
    );
    assert!(set("self_test", json!(false)).actions.is_empty());
}

#[test]
fn heiman_ir_remote_responses_and_commands() {
    let reg = registry();
    let (def, dev) = def_dev(&reg, "IRControl-EM", "HEIMAN", "HS1IRC");
    let cluster = "heimanSpecificInfraRedRemote";
    let conv = |t: &str, data: Json| convert(&reg, &def, &dev, msg(cluster, t, data));
    assert_eq!(
        conv(
            "commandStudyKeyRsp",
            json!({"id": 2, "keyCode": 5, "result": 1})
        ),
        json!({"action": "learn", "action_result": "success", "action_key_code": 5, "action_id": 2})
    );
    assert_eq!(
        conv("commandCreateIdRsp", json!({"id": 255, "modelType": 3})),
        json!({"action": "create", "action_result": "error", "action_model_type": 3})
    );
    // the list in two packets: { id, model type, number of keys, keys.. }
    let packet = |number: i64, list: Vec<i64>| {
        let length = list.len();
        conv(
            "commandGetIdAndKeyCodeListRsp",
            json!({"packetsTotal": 2, "packetNumber": number, "packetLength": length, "learnedDevicesList": list}),
        )
    };
    assert_eq!(packet(1, vec![1, 3, 2, 10, 11]), json!({}));
    assert_eq!(
        packet(2, vec![2, 4, 0]),
        json!({"devices": [
            {"id": 1, "model_type": 3, "key_codes": [10, 11]},
            {"id": 2, "model_type": 4, "key_codes": []},
        ]})
    );

    let set =
        |key: &str, value: Json| set_with(&reg, &def, &dev, json!({}), json!({ key: value }), key);
    let r = set("send_key", json!({"id": 2, "key_code": 5})).unwrap();
    // sent without a manufacturer code, not even the custom cluster's
    let (command, options) = with_options(&r.actions[0]);
    assert!(options.no_manufacturer_code);
    assert_eq!(command_in(&def, &command), (cluster, 0xf0, &[2, 5][..]));
    let r = set("get_list", json!({})).unwrap();
    let (command, _) = with_options(&r.actions[0]);
    assert_eq!(command_in(&def, &command), (cluster, 0xf6, &[][..]));
    let err = set("learn", json!(3)).unwrap_err();
    assert!(
        err.to_string()
            .contains("undefined is not a object, got number (3)"),
        "{err}"
    );

    def_dev(&reg, "IRControl2-EF-3.0", "HEIMAN", "HS2IRC");
}
