//! TS0601_rcbo (definitions/tuya/ts0601_rcbo.rhai): herdsman's `legacy.fz.hoch_din` /
//! `legacy.tz.hoch_din` and the local threshold converter, written as script closures; the
//! `send_dp(.., #{ send_command: "sendData" })` overload and `to_number`; SPM02's thresholds
//! datapoint.

use serde_json::{Value as Json, json};

use super::*;

const DATA_REQUEST: u8 = 0x00;
const SEND_DATA: u8 = 0x04;

fn rcbo(reg: &Registry) -> (Arc<Definition>, DeviceRecord) {
    let dev = tuya_device("TS0601", "_TZE200_hkdl5fmv");
    let def = reg.find_device(&dev).expect("TS0601_rcbo");
    (def, dev)
}

/// `(command id, [dp, type, len_hi, len_lo, data..])` of each Tuya command.
fn sent(actions: &[Action]) -> Vec<(u8, Vec<u8>)> {
    actions
        .iter()
        .map(|a| {
            let (cluster, id, payload) = command_of(a);
            assert_eq!(cluster, "manuSpecificTuya");
            (id, payload[2..].to_vec())
        })
        .collect()
}

fn set(state: Json, key: &str, value: Json) -> anyhow::Result<SetResult> {
    let reg = registry();
    let (def, dev) = rcbo(&reg);
    set_with(&reg, &def, &dev, state, json!({ key: value }), key)
}

/// `hoch_din` reads the first datapoint: big endian words, scaled; three phase power; the
/// threshold datapoints unpacked into their settings.
#[test]
fn rcbo_from_zigbee() {
    let reg = registry();
    let (def, dev) = rcbo(&reg);
    // datapoint tables drop a repeated transaction (`hasAlreadyProcessedMessage`)
    let state = |tsn: u8, dp: u8, datatype: u8, data: Json| {
        let dp = json!({"dp": dp, "datatype": datatype, "data": data});
        let message = json!({"seq": 1, "dpValues": [dp]});
        let report = cmd("manuSpecificTuya", "commandDataReport", 1, tsn, message);
        convert(&reg, &def, &dev, report)
    };
    assert_eq!(
        state(1, 1, 1, json!([1])),
        json!({"state": "ON", "trip": "clear"})
    );
    assert_eq!(
        state(2, 101, 0, json!([0x08, 0xfd])),
        json!({"voltage": 230.1})
    );
    assert_eq!(
        state(3, 102, 0, json!([0, 0x13, 0x88])),
        json!({"current": 5})
    );
    let power = json!([0, 0x04, 0xd2, 0, 0x01, 0xf4, 0, 0, 0x64, 0, 0, 0x0a]);
    assert_eq!(
        state(4, 103, 0, power),
        json!({"power": 123.4, "power_l1": 50, "power_l2": 10, "power_l3": 1})
    );
    assert_eq!(
        state(5, 110, 0, json!([0x0a, 0xf0, 1, 0, 0x05, 0xdc, 0, 1])),
        json!({
            "over_voltage_threshold": 280, "over_voltage_trip": "ON", "over_voltage_alarm": "OFF",
            "under_voltage_threshold": 150, "under_voltage_trip": "OFF", "under_voltage_alarm": "ON",
        })
    );
    assert_eq!(
        state(6, 112, 0, json!([0x8a, 1, 0])),
        json!({
            "over_temperature_threshold": -10,
            "over_temperature_trip": "ON",
            "over_temperature_alarm": "OFF",
        })
    );
    assert_eq!(
        state(7, 26, 4, json!([10])),
        json!({"alarm": "over leakage current threshold"})
    );
    // faultCode 3 is not in the lookup: no alarm
    assert_eq!(state(8, 26, 4, json!([3])), json!({}));
    assert_eq!(
        state(9, 114, 3, json!(b" 2207001 ".to_vec())),
        json!({"meter_number": "2207001"})
    );
}

/// `hoch_din`'s set: state with dataRequest, power on behaviour and trip reset with sendData.
#[test]
fn rcbo_to_zigbee() {
    let r = set(json!({}), "state", json!("ON")).unwrap();
    assert_eq!(sent(&r.actions), [(DATA_REQUEST, vec![1, 1, 0, 1, 1])]);
    assert_eq!(Json::Object(r.state), json!({"state": "ON"}));
    let r = set(json!({}), "power_on_behavior", json!("previous")).unwrap();
    assert_eq!(sent(&r.actions), [(SEND_DATA, vec![27, 4, 0, 1, 2])]);
    let r = set(json!({}), "trip", json!("clear")).unwrap();
    assert_eq!(sent(&r.actions), [(SEND_DATA, vec![116, 1, 0, 1, 1])]);
    // anything but "clear" sends nothing, the state is "clear" still
    let r = set(json!({}), "trip", json!("trip")).unwrap();
    assert!(r.actions.is_empty());
    assert_eq!(Json::Object(r.state), json!({"trip": "clear"}));
}

/// The threshold converter resends the whole datapoint: the other settings from the state,
/// herdsman's defaults for those not reported yet.
#[test]
fn rcbo_thresholds() {
    let state = json!({"over_voltage_trip": "ON", "under_voltage_threshold": 180});
    let r = set(state, "over_voltage_threshold", json!(260)).unwrap();
    assert_eq!(
        sent(&r.actions),
        [(
            SEND_DATA,
            vec![110, 0, 0, 8, 0x0a, 0x28, 1, 0, 0x07, 0x08, 0, 0]
        )]
    );
    assert_eq!(
        Json::Object(r.state),
        json!({"over_voltage_threshold": 260})
    );

    let r = set(json!({}), "over_temperature_threshold", json!(-10)).unwrap();
    assert_eq!(
        sent(&r.actions),
        [(SEND_DATA, vec![112, 0, 0, 3, 138, 0, 0])]
    );
    let r = set(json!({}), "over_current_threshold", json!(40)).unwrap();
    assert_eq!(
        sent(&r.actions),
        [(SEND_DATA, vec![111, 0, 0, 5, 0, 0x9c, 0x40, 0, 0])]
    );
    let r = set(json!({}), "over_leakage_current_trip", json!("ON")).unwrap();
    assert_eq!(
        sent(&r.actions),
        [(SEND_DATA, vec![109, 0, 0, 8, 0, 0, 0, 0, 30, 1, 0, 0])]
    );
    let err = set(json!({}), "over_current_threshold", json!("x")).unwrap_err();
    assert!(
        err.to_string()
            .contains("'over_current_threshold' is not a number, got string (x)"),
        "{err}"
    );
}

/// SPM02's `spm02Thresholds`: datapoint 18 holds every alarm as `[id, enabled, value (BE)]`; a
/// set resends all of them, from the message, else the state, else herdsman's defaults.
#[test]
fn spm02_thresholds() {
    let reg = registry();
    let dev = tuya_device("TS0601", "_TZE204_ves1ycwx");
    let def = reg.find_device(&dev).expect("SPM02");
    let dp = json!({"dp": 18, "datatype": 0, "data": [1, 1, 0, 63, 4, 0, 0, 190, 5, 1, 0, 0]});
    let message = json!({"seq": 1, "dpValues": [dp]});
    let report = cmd("manuSpecificTuya", "commandDataReport", 1, 1, message);
    assert_eq!(
        convert(&reg, &def, &dev, report),
        json!({
            "over_current_alarm": "ON", "over_current_threshold": 63,
            "under_voltage_alarm": "OFF", "under_voltage_threshold": 190,
            "phase_loss_alarm": "ON",
        })
    );

    let state = json!({"over_voltage_threshold": 260, "device_locating": "ON"});
    let message = json!({"over_current_threshold": 50});
    let r = set_with(&reg, &def, &dev, state, message, "over_current_threshold").unwrap();
    #[rustfmt::skip]
    let data = vec![
        18, 0, 0, 28,
        1, 1, 0, 50,
        2, 0, 0, 10,
        3, 1, 1, 4,
        4, 0, 0, 180,
        5, 1, 0, 0,
        7, 1, 0, 0,
        9, 1, 0, 0,
    ];
    assert_eq!(sent(&r.actions), [(DATA_REQUEST, data)]);
}

/// SDM01 (herdsman-converters 26.139.0 `sdm01Variant` / `sdm01V2Only`): the V2 firmware reports
/// datapoints of its own (phase C, totals) and moves phase A / B values to other datapoints.
/// The first V2 datapoint is remembered in `device.meta.sdm01V2`, and counts for the datapoints
/// after it in the same message.
#[test]
fn sdm01_firmware_variants() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE204_ugekduaj");
    let v1 = convert_in(
        &reg,
        &def,
        &dev,
        json!({}),
        report(json!([value_dp(103, 1500), value_dp(112, 1234)])),
    );
    assert_eq!(v1, json!({ "current_a": 1.5, "energy_a": 12.34 }));
    // a V2 datapoint first: the variants after it are V2 values
    let mixed = report(json!([
        value_dp(103, 2301),
        value_dp(121, 2290),
        value_dp(112, 2310)
    ]));
    assert_eq!(
        convert_in(&reg, &def, &dev, json!({}), mixed.clone()),
        json!({ "current_a": 2.301, "voltage_c": 229, "voltage_b": 231 })
    );
    let empty = Payload::new();
    let dev_arc = Arc::new(dev.test_copy());
    let meta = tuya_meta(&reg, &def, &dev_arc, &empty, None);
    assert_eq!(
        reg.respond(&def, &mixed, &meta.meta),
        [Action::set_device_field(
            DeviceField::Meta("sdm01V2".into()),
            true
        )]
    );
    let mut v2 = dev.test_copy();
    v2.meta.insert("sdm01V2".into(), json!(true));
    assert_eq!(
        convert_in(
            &reg,
            &def,
            &v2,
            json!({}),
            report(json!([value_dp(103, 2301), value_dp(118, 520)]))
        ),
        json!({ "voltage_a": 230.1, "energy_b": 5.2 })
    );
    let v2 = Arc::new(v2);
    let meta = tuya_meta(&reg, &def, &v2, &empty, None);
    assert!(reg.respond(&def, &mixed, &meta.meta).is_empty());

    // `sdm01V2Only` keeps only `from`: a V2 key can't be set (herdsman: "No datapoint defined");
    // `power` is the first datapoint of its name (111, raw), which can be set
    assert_eq!(reg.find_converter(&def, "current_c"), None);
    let set = set_with(&reg, &def, &dev, json!({}), json!({"power": 5}), "power").unwrap();
    assert_eq!(sent(&set.actions)[0].1[..2], [111, 2]);
}
