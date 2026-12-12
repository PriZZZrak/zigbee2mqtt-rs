//! herdsman's legacy Tuya dimmers and lights (lib/legacy.ts): `tuya_dimmer` /
//! `tuya_dimmer_state` / `tuya_dimmer_level`, `tuya_light_wz5` (Skydance WZ5) and
//! `ZB006X_settings` (Fantem ZB006-X). Expected values worked out from herdsman's code.

use serde_json::{Value as Json, json};

use super::*;

fn bool_dp(dp: u8, value: bool) -> Json {
    json!({"dp": dp, "datatype": 1, "data": [u8::from(value)]})
}

fn enum_dp(dp: u8, value: u8) -> Json {
    json!({"dp": dp, "datatype": 4, "data": [value]})
}

/// A string (type 3) datapoint.
fn string_dp(dp: u8, text: &str) -> Json {
    json!({"dp": dp, "datatype": 3, "data": text.as_bytes()})
}

fn tuya(reg: &Registry, model_id: &str, manufacturer: &str) -> (Arc<Definition>, DeviceRecord) {
    let dev = tuya_device(model_id, manufacturer);
    let def = reg.find_device(&dev).expect(manufacturer);
    (def, dev)
}

/// `convertSet` of `key` with the device's cached `state`.
fn set_with(
    reg: &Registry,
    (def, dev): (&Definition, &DeviceRecord),
    key: &str,
    value: Json,
    state: Json,
) -> anyhow::Result<SetResult> {
    let message = data(json!({ key: value.clone() }));
    let (state, options) = (data(state), Payload::new());
    let dev = &Arc::new(dev.test_copy());
    let meta = Meta::new(def, dev, reg.store(), &options, &state).for_set(&message);
    let index = reg.find_converter(def, key).expect("converter");
    Ok(reg.run_set(def, index, key, &value, &meta)?)
}

fn set(
    reg: &Registry,
    def: (&Definition, &DeviceRecord),
    key: &str,
    value: Json,
) -> anyhow::Result<SetResult> {
    set_with(reg, def, key, value, json!({}))
}

/// The sequence number (uint16, little endian) and the datapoints of a `dataRequest`.
fn request(r: &SetResult) -> (Vec<u8>, Vec<u8>) {
    let [action] = r.actions.as_slice() else {
        panic!("one command: {:?}", r.actions)
    };
    let (cluster, id, payload) = command_of(action);
    assert_eq!((cluster, id), ("manuSpecificTuya", 0x00));
    (payload[..2].to_vec(), payload[2..].to_vec())
}

/// `tuya_dimmer` of a dimmer on datapoint 3, levels 10..1000; state and level are sent with
/// transaction 1.
#[test]
fn legacy_dimmer() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "gq8b1uv", "_TZE200_abcdefgh");
    let state = |dp| convert(&reg, &def, &dev, report(json!([dp])));
    assert_eq!(state(bool_dp(1, true)), json!({"state": "ON"}));
    // mapNumberRange(500, 10, 1000, 0, 254) = 125.7
    assert_eq!(
        state(value_dp(3, 500)),
        json!({"brightness": 126, "level": 500})
    );
    // any datapoint of type value is the level (logged as unexpected)
    assert_eq!(
        state(value_dp(7, 10)),
        json!({"brightness": 0, "level": 10})
    );
    assert_eq!(state(enum_dp(3, 1)), json!({}));

    let def = (&*def, &dev);
    let r = set(&reg, def, "state", json!("ON")).unwrap();
    assert_eq!(request(&r), (vec![1, 0], vec![1, 1, 0, 1, 1]));
    assert!(r.state.is_empty());
    // `value === "ON"` is strict
    let r = set(&reg, def, "state", json!("on")).unwrap();
    assert_eq!(request(&r).1, [1, 1, 0, 1, 0]);
    // 127 of 254 is 500 of 1000
    let r = set(&reg, def, "brightness", json!(127)).unwrap();
    assert_eq!(request(&r), (vec![1, 0], vec![3, 2, 0, 4, 0, 0, 1, 244]));
    let r = set(&reg, def, "brightness_percent", json!("25")).unwrap();
    assert_eq!(request(&r).1, [3, 2, 0, 4, 0, 0, 0, 250]);
    let r = set(&reg, def, "level", json!(99.6)).unwrap();
    assert_eq!(request(&r).1, [3, 2, 0, 4, 0, 0, 0, 100]);
    let r = set(&reg, def, "max_brightness", json!(255)).unwrap();
    assert_eq!(request(&r).1, [5, 2, 0, 4, 0, 0, 3, 232]);
    let err = |key, value| set(&reg, def, key, value).unwrap_err().to_string();
    assert_eq!(
        err("brightness", json!(255)),
        "Dimmer brightness is out of range 0..254"
    );
    assert_eq!(
        err("level", json!(1001)),
        "Dimmer level is out of range 0..1000"
    );
    // herdsman's text for max_brightness names min_brightness
    assert_eq!(
        err("max_brightness", json!(0)),
        "Dimmer min_brightness is out of range 1..255"
    );
    assert_eq!(
        err("brightness_min", json!("x")),
        "Dimmer brightness_min is out of range 0..100"
    );
}

/// `tuya_dimmer` of the dimmers with the level on datapoint 2 and minimum / maximum levels.
#[test]
fn legacy_dimmer_earda() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "gq8b1uv", "_TZE200_3p5ydos3");
    let state = |dp| convert(&reg, &def, &dev, report(json!([dp])));
    assert_eq!(state(value_dp(2, 1000)), json!({"brightness": 254}));
    assert_eq!(state(value_dp(3, 0)), json!({"min_brightness": 1}));
    assert_eq!(state(value_dp(5, 500)), json!({"max_brightness": 128}));
    assert_eq!(state(value_dp(4, 500)), json!({}));

    let def = (&*def, &dev);
    let r = set(&reg, def, "brightness", json!(254)).unwrap();
    assert_eq!(request(&r).1, [2, 2, 0, 4, 0, 0, 3, 232]);
    // min_brightness is datapoint 3 for every dimmer
    let r = set(&reg, def, "min_brightness", json!(1)).unwrap();
    assert_eq!(request(&r).1, [3, 2, 0, 4, 0, 0, 0, 0]);

    // _TZE200_swaamsoy: datapoint 2, levels 10..1000
    let (def, dev) = tuya(&reg, "gq8b1uv", "_TZE200_swaamsoy");
    let state = |dp| convert(&reg, &def, &dev, report(json!([dp])));
    assert_eq!(state(value_dp(2, 1000)), json!({"brightness": 254}));
    assert_eq!(state(value_dp(3, 1000)), json!({}));
}

/// `tuya_light_wz5` with `meta.separateWhite` (WZ5_rgbw): the white channel is
/// `white_brightness`, `brightness` goes with the color.
#[test]
fn legacy_light_wz5_separate_white() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_3thxjahu");
    assert!(def.flags.separate_white);
    let state = |dps| convert(&reg, &def, &dev, report(dps));
    assert_eq!(
        state(json!([bool_dp(1, true), value_dp(3, 500)])),
        json!({"state": "ON", "white_brightness": 128})
    );
    // hue 0x78, saturation 0x1f4 of 1000, brightness 0x3e8 of 1000
    assert_eq!(
        state(json!([string_dp(5, "007801f403e8")])),
        json!({"color_mode": "hs", "color": {"hue": 120, "saturation": 50}, "brightness": 255})
    );
    assert_eq!(
        state(json!([value_dp(4, 1000)])),
        json!({"color_temp": 250})
    );

    let def = (&*def, &dev);
    // white mode (enum 0 on datapoint 2), then the level
    let r = set(&reg, def, "white_brightness", json!(255)).unwrap();
    assert_eq!(request(&r).1, [2, 4, 0, 1, 0, 3, 2, 0, 4, 0, 0, 3, 232]);
    assert_eq!(Json::Object(r.state), json!({"white_brightness": 255}));

    // color mode, then "hhhhssssbbbb" as characters; the brightness from the state
    let color = json!({"hue": 120, "saturation": 50});
    let r = set_with(&reg, def, "color", color.clone(), json!({"brightness": 51})).unwrap();
    let mut expected = vec![2, 4, 0, 1, 1, 5, 3, 0, 12];
    expected.extend(b"007801f400c8");
    assert_eq!(request(&r).1, expected);
    assert_eq!(
        Json::Object(r.state),
        json!({"color": color, "color_mode": "hs"})
    );

    // brightness: the hue from the state, saturation 0 is falsy (1000 then)
    let state = json!({"color": {"hue": 10, "saturation": 0}});
    let r = set_with(&reg, def, "brightness", json!(255), state).unwrap();
    assert_eq!(&request(&r).1[9..], b"000a03e803e8");
    assert_eq!(Json::Object(r.state), json!({"brightness": 255}));

    // a hue of 360 or more is 359; `{b}` makes the brightness the whole value (NaN)
    let r = set(&reg, def, "color", json!({"h": 400, "b": 10})).unwrap();
    assert_eq!(&request(&r).1[9..], b"016703e80NaN");

    // color_temp is clamped to 250..454 and sent reversed on 0..1000
    let r = set(&reg, def, "color_temp", json!(500)).unwrap();
    assert_eq!(request(&r).1, [2, 4, 0, 1, 0, 4, 2, 0, 4, 0, 0, 0, 0]);
    assert_eq!(Json::Object(r.state), json!({"color_temp": 454}));
    let r = set(&reg, def, "color_temp", json!(352)).unwrap();
    assert_eq!(&request(&r).1[5..], [4, 2, 0, 4, 0, 0, 1, 244]);
}

/// `tuya_light_wz5` without `separateWhite` (WZ5_dim_1): `brightness` is the white level.
#[test]
fn legacy_light_wz5_dim() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_6qoazbre");
    assert!(!def.flags.separate_white);
    assert_eq!(
        convert(&reg, &def, &dev, report(json!([value_dp(3, 1000)]))),
        json!({"brightness": 255})
    );
    let def = (&*def, &dev);
    let r = set(&reg, def, "brightness", json!(0)).unwrap();
    assert_eq!(request(&r).1, [2, 4, 0, 1, 0, 3, 2, 0, 4, 0, 0, 0, 0]);
    assert_eq!(Json::Object(r.state), json!({"brightness": 0}));
    assert_eq!(
        set(&reg, def, "brightness", json!(256))
            .unwrap_err()
            .to_string(),
        "Dimmer brightness is out of range 0..255"
    );
    // tuya_dimmer_state comes first for `state`
    let r = set(&reg, def, "state", json!("OFF")).unwrap();
    assert_eq!(request(&r), (vec![1, 0], vec![1, 1, 0, 1, 0]));
}

/// `ZB006X_settings`: enums on `activeStatusReport`, written with `sendData`.
#[test]
fn legacy_zb006x_settings() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS110F", "_TZ3210_lfbz816s");
    let state = |dp| {
        let data = json!({"seq": 1, "dpValues": [dp]});
        let m = msg("manuSpecificTuya", "commandActiveStatusReport", data);
        convert(&reg, &def, &dev, m)
    };
    assert_eq!(state(enum_dp(103, 3)), json!({"switch_type": "rotary"}));
    assert_eq!(state(value_dp(106, 5)), json!({"switch_status": 5}));
    assert_eq!(state(enum_dp(112, 2)), json!({"load_type": "unknown"}));
    assert_eq!(
        state(enum_dp(101, 2)),
        json!({"power_supply_mode": "with_neutral"})
    );
    assert_eq!(state(enum_dp(111, 0)), json!({}));

    let r = set(&reg, (&def, &dev), "control_mode", json!("both")).unwrap();
    let [action] = r.actions.as_slice() else {
        panic!("one command")
    };
    let (cluster, id, payload) = command_of(action);
    // sendData
    assert_eq!((cluster, id), ("manuSpecificTuya", 0x04));
    assert_eq!(&payload[2..], [109, 4, 0, 1, 2]);
}
