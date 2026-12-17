//! `philips.m.light` (9290012573A). Expected frames and states from herdsman-converters 26.125.0
//! run against a recording endpoint.

use serde_json::{Value as Json, json};

use super::*;

const PHILIPS2: u16 = 0xfc03;

fn hue_device(philips2: bool) -> DeviceRecord {
    let mut dev = device("LCT015");
    dev.ep_list = vec![11];
    let ep = dev.endpoint_mut(11);
    ep.in_cluster_list = vec![0x0006, 0x0008, 0x0300];
    if philips2 {
        ep.in_cluster_list.push(PHILIPS2);
    }
    ep.cache_attributes(
        "lightingColorCtrl",
        &data(json!({"colorCapabilities": 0x1f})),
    );
    dev
}

fn set(
    reg: &Registry,
    def: &Definition,
    dev: &DeviceRecord,
    options: Json,
    state: Json,
    message: Json,
    key: &str,
) -> anyhow::Result<SetResult> {
    let (options, state, message) = (data(options), data(state), data(message));
    let dev = &Arc::new(dev.test_copy());
    let meta = Meta::new(def, dev, reg.store(), &options, &state).for_set(&message);
    let index = reg.find_converter(def, key).expect("converter");
    Ok(reg.run_set(def, index, key, &message[key], &meta)?)
}

/// `(cluster, command, payload as hex, manufacturer code)` of the commands
fn commands(actions: &[Action]) -> Vec<(String, u8, String, Option<u16>)> {
    actions
        .iter()
        .filter_map(|a| match a {
            Action::Zcl(ZclAction::Command(c)) => {
                let (id, payload) = wire(c);
                let hex = payload.iter().map(|b| format!("{b:02x}")).collect();
                Some((c.cluster.clone(), id, hex, c.manufacturer_code))
            }
            _ => None,
        })
        .collect()
}

fn multi_color(hex: &str) -> (String, u8, String, Option<u16>) {
    (
        "manuSpecificPhilips2".into(),
        0x00,
        hex.into(),
        Some(0x100b),
    )
}

#[test]
fn hue_native_control_sends_one_multi_color() {
    let reg = registry();
    let def = reg.find(Some("LCT015"), None).expect("9290012573A");
    let dev = hue_device(true);
    let native = json!({"hue_native_control": true});
    let r = set(
        &reg,
        &def,
        &dev,
        native.clone(),
        json!({}),
        json!({"state": "ON", "brightness": 100, "transition": 1}),
        "state",
    )
    .unwrap();
    assert_eq!(commands(&r.actions), [multi_color("130001640a00")]);
    assert_eq!(
        Json::Object(r.state),
        json!({"state": "ON", "brightness": 100})
    );
    // a color change stops the running effect
    let r = set(
        &reg,
        &def,
        &dev,
        native,
        json!({"effect": "candle"}),
        json!({"color": {"hex": "#ff0000"}, "effect_speed": 0.5}),
        "color",
    )
    .unwrap();
    assert_eq!(commands(&r.actions), [multi_color("880059b39e4c7f")]);
    assert_eq!(
        Json::Object(r.state),
        json!({"color_mode": "xy", "color": {"x": 0.7006, "y": 0.2993}, "effect": "none"})
    );
}

#[test]
fn hue_default_uses_standard_converters() {
    let reg = registry();
    let def = reg.find(Some("LCT015"), None).expect("9290012573A");
    // without the option (and for lights without the Philips2 cluster) the standard converters
    for dev in [hue_device(true), hue_device(false)] {
        let r = set(
            &reg,
            &def,
            &dev,
            json!({"hue_native_control": true}),
            json!({}),
            json!({"state": "OFF"}),
            "state",
        );
        let r = r.unwrap();
        let expected = if dev
            .endpoint(11)
            .unwrap()
            .in_cluster_list
            .contains(&PHILIPS2)
        {
            vec![multi_color("010000")]
        } else {
            vec![("genOnOff".to_string(), 0x00, String::new(), None)]
        };
        assert_eq!(commands(&r.actions), expected);
    }
    // standard converters for the core keys, effect_color natively (keeping the effect)
    let r = set(
        &reg,
        &def,
        &hue_device(true),
        json!({}),
        json!({"effect": "fireplace"}),
        json!({"effect_color": "#00ff00", "brightness": 50}),
        "effect_color",
    )
    .unwrap();
    assert_eq!(
        commands(&r.actions),
        [
            (
                "genLevelCtrl".to_string(),
                0x04,
                "3200000000".to_string(),
                None
            ),
            multi_color("2800222c2dbf02"),
        ]
    );
    assert_eq!(
        Json::Object(r.state),
        json!({"color_mode": "xy", "color": {"x": 0.1724, "y": 0.7468}, "effect": "fireplace"})
    );
}

#[test]
fn hue_effects_and_power_on_behavior() {
    let reg = registry();
    let def = reg.find(Some("LCT015"), None).expect("9290012573A");
    let dev = hue_device(true);
    let r = set(
        &reg,
        &def,
        &dev,
        json!({}),
        json!({}),
        json!({"effect": "candle", "effect_speed": 0.25}),
        "effect",
    )
    .unwrap();
    assert_eq!(commands(&r.actions), [multi_color("a10001013f")]);
    assert_eq!(
        Json::Object(r.state),
        json!({"effect": "candle", "effect_speed": 0.25})
    );
    let r = set(
        &reg,
        &def,
        &dev,
        json!({}),
        json!({}),
        json!({"effect": "stop_effect"}),
        "effect",
    )
    .unwrap();
    assert_eq!(
        commands(&r.actions),
        [
            multi_color("200000"),
            ("genIdentify".to_string(), 0x40, "ff00".to_string(), None)
        ]
    );

    let r = set(
        &reg,
        &def,
        &dev,
        json!({}),
        json!({}),
        json!({"hue_power_on_behavior": "on", "hue_power_on_brightness": 255,
               "hue_power_on_color_temperature": 300}),
        "hue_power_on_behavior",
    )
    .unwrap();
    let writes: Vec<(String, String, Json, Option<u16>)> = r
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::Zcl(ZclAction::Write {
                cluster,
                attributes,
                manufacturer_code,
                ..
            }) => Some((
                cluster.clone(),
                attributes[0].0.clone(),
                attributes[0].2.clone(),
                *manufacturer_code,
            )),
            _ => None,
        })
        .collect();
    let w = |c: &str, a: &str, v: Json, m: Option<u16>| (c.to_string(), a.to_string(), v, m);
    assert_eq!(
        writes,
        [
            w("genOnOff", "16387", json!(1), None),
            w("genLevelCtrl", "16384", json!(254), None),
            w("lightingColorCtrl", "16400", json!(300), None),
            w("lightingColorCtrl", "3", json!(65535), Some(0x100b)),
            w("lightingColorCtrl", "4", json!(65535), Some(0x100b)),
        ]
    );
    let err = set(
        &reg,
        &def,
        &dev,
        json!({}),
        json!({}),
        json!({"hue_power_on_brightness": 10}),
        "hue_power_on_brightness",
    )
    .unwrap_err();
    assert_eq!(
        err.to_string(),
        "Provide a value for 'hue_power_on_behavior'"
    );
}

#[test]
fn hue_state_reports_decode() {
    let reg = registry();
    let def = reg.find(Some("LCT015"), None).expect("9290012573A");
    let dev = hue_device(true);
    // on, brightness 254, xy, fade 4, candle, speed 127
    let blob: Vec<u8> = vec![
        0xbb, 0x00, 0x01, 0xfe, 0xff, 0x7f, 0xff, 0x3f, 0x04, 0x00, 0x01, 0x7f,
    ];
    let p = convert(
        &reg,
        &def,
        &dev,
        msg(
            "manuSpecificPhilips2",
            "attributeReport",
            json!({"state": blob}),
        ),
    );
    assert_eq!(p["philips_raw"], json!("bb0001feff7fff3f0400017f"));
    assert_eq!(
        (
            &p["state"],
            &p["brightness"],
            &p["effect"],
            &p["transition"],
            &p["color_mode"]
        ),
        (
            &json!("ON"),
            &json!(254),
            &json!("candle"),
            &json!(0.4),
            &json!("xy")
        )
    );
}

#[test]
fn hue_gradients() {
    let reg = registry();
    let def = reg.find(Some("LCX027"), None).expect("929004582001");
    let mut dev = hue_device(true);
    dev.model_id = Some("LCX027".into());
    let r = set(
        &reg,
        &def,
        &dev,
        json!({}),
        json!({}),
        json!({"gradient": ["#ff0000", "#00ff00", "#0000ff"], "gradient_style": "mirrored",
               "transition": 2}),
        "gradient",
    )
    .unwrap();
    assert_eq!(
        commands(&r.actions),
        [multi_color("500114000d30040000f3620cc153e741bf5c1800")]
    );
    assert_eq!(Json::Object(r.state), json!({"gradient_style": "mirrored"}));
    let r = set(
        &reg,
        &def,
        &dev,
        json!({}),
        json!({}),
        json!({"gradient_scene": "blossom"}),
        "gradient_scene",
    )
    .unwrap();
    assert_eq!(
        commands(&r.actions),
        [multi_color(
            "50010400135000000039d553d2955ba5287a9f697e25fb802800"
        )]
    );
}

/// `m.identify({endpointNames: ["top", "bottom"]})` (046677585235): one identify per endpoint,
/// sent to the addressed endpoint.
#[test]
fn identify_per_endpoint_name() {
    let reg = registry();
    let def = reg.find(Some("LCW004"), None).expect("046677585235");
    let dev = with_endpoints(
        device("LCW004"),
        &[(11, &[0x0003, 0x0006], &[]), (12, &[0x0003, 0x0006], &[])],
    );
    let identify: Vec<_> = def.payload(Some(&dev))["exposes"]
        .as_array()
        .expect("exposes")
        .iter()
        .filter(|e| e["name"] == "identify")
        .map(|e| e["property"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(identify, ["identify_top", "identify_bottom"]);
    let (actions, _) =
        set_routed(&reg, &def, &dev, None, "identify_bottom", json!("identify")).unwrap();
    let Action::Zcl(ZclAction::Command(ZclCommand {
        endpoint,
        cluster,
        payload,
        ..
    })) = &actions[0]
    else {
        panic!("command expected: {actions:?}");
    };
    // identifytime: identify_timeout (default 3)
    assert_eq!(
        (
            *endpoint,
            cluster.as_str(),
            payload.as_bytes().expect("encoded")
        ),
        (Some(12), "genIdentify", &[3u8, 0][..])
    );
}

/// The Hue dimmer switch gen 2 (929002398602, RWL022): `hueNotification` frames of
/// `manuSpecificPhilips` decoded with the definition's custom cluster
/// (philips.m.addManuSpecificPhilipsCluster), then philips.fz.hue_dimmer_switch. Expected values
/// from herdsman-converters 26.139.0's converters (`hue_dimmer_switch`, `battery`,
/// `command_recall`), run in node on the same messages and options.
mod hue_dimmer_switch_gen2 {
    use protocol::zcl::Clusters;
    use serde_json::{Value as Json, json};

    use super::*;

    const PHILIPS: u16 = 0xfc00;
    const SIGNIFY: u16 = 0x100b;

    fn rwl022(reg: &Registry) -> (Arc<Definition>, DeviceRecord) {
        let dev = device("RWL022");
        (def_of(reg, &dev, "929002398602"), dev)
    }

    /// The `hueNotification` payload as the device sends it: button, unknown1 (uint24, the
    /// 3145728 zigbee2mqtt logs show), type, unknown2, time, unknown3.
    fn notification(clusters: &Clusters<'_>, button: u8, kind: u8) -> ZclMessage {
        let payload = [button, 0x00, 0x00, 0x30, kind, 0x00, 0x00, 0x00];
        let (name, data) = clusters
            .decode_command(PHILIPS, Some(SIGNIFY), true, 0x00, &payload)
            .expect("hueNotification");
        assert_eq!(name, "hueNotification");
        let cmd = format!("command{}{}", name[..1].to_uppercase(), &name[1..]);
        msg("manuSpecificPhilips", &cmd, Json::Object(data))
    }

    #[test]
    fn decodes_hue_notification() {
        let reg = registry();
        let (def, _) = rwl022(&reg);
        let m = notification(&def.clusters(), 2, 1);
        assert_eq!(
            Json::Object(m.data.clone()),
            json!({"button": 2, "unknown1": 3145728, "type": 1, "unknown2": 0, "time": 0,
                   "unknown3": 0})
        );
    }

    #[test]
    fn button_actions() {
        let reg = registry();
        let (def, dev) = rwl022(&reg);
        let clusters = def.clusters();
        let action = |button, kind| {
            convert(&reg, &def, &dev, notification(&clusters, button, kind))["action"].clone()
        };
        // buttonLookup {1: on, 2: up, 3: down, 4: off}, typeLookup {0: press, 1: hold,
        // 2: press_release, 3: hold_release}
        assert_eq!(action(1, 0), "on_press");
        assert_eq!(action(2, 2), "up_press_release");
        assert_eq!(action(3, 3), "down_hold_release");
        assert_eq!(action(4, 1), "off_hold");
    }

    #[test]
    fn hold_duration_and_repeated_frames() {
        let reg = registry();
        let (def, dev) = rwl022(&reg);
        let clusters = def.clusters();
        // a hold without a press before it: Date.now() - undefined is NaN, published as null
        assert_eq!(
            convert(&reg, &def, &dev, notification(&clusters, 1, 1)),
            json!({"action": "on_hold", "action_duration": null})
        );
        let press = notification(&clusters, 1, 0);
        assert_eq!(
            convert(&reg, &def, &dev, press.clone()),
            json!({"action": "on_press"})
        );
        // hasAlreadyProcessedMessage: the same transaction again publishes nothing
        assert_eq!(convert(&reg, &def, &dev, press), json!({}));
        let hold = convert(&reg, &def, &dev, notification(&clusters, 1, 1));
        assert_eq!(hold["action"], "on_hold");
        let duration = hold["action_duration"].as_f64().expect("seconds");
        assert!((0.0..5.0).contains(&duration), "{hold}");
        // herdsman compares with "release", which no type is: a release has no duration
        assert_eq!(
            convert(&reg, &def, &dev, notification(&clusters, 1, 3)),
            json!({"action": "on_hold_release"})
        );
    }

    #[test]
    fn simulated_brightness() {
        let reg = registry();
        let (def, dev) = rwl022(&reg);
        let clusters = def.clusters();
        let with = |options: Json, button, kind| {
            convert_with(
                &reg,
                &def,
                &dev,
                options,
                notification(&clusters, button, kind),
            )
        };
        // without the option nothing is simulated
        assert_eq!(with(json!({}), 2, 0), json!({"action": "up_press"}));
        // delta 35 by default, from 255, kept within 0..255
        let default = json!({"simulated_brightness": {}});
        assert_eq!(
            with(default.clone(), 2, 0),
            json!({"action": "up_press", "brightness": 255, "action_brightness_delta": 35})
        );
        assert_eq!(
            with(default.clone(), 3, 2),
            json!({"action": "down_press_release", "brightness": 220,
                   "action_brightness_delta": -35})
        );
        let delta = json!({"simulated_brightness": {"delta": 100}});
        assert_eq!(
            with(delta.clone(), 3, 0),
            json!({"action": "down_press", "brightness": 120, "action_brightness_delta": -100})
        );
        assert_eq!(
            with(delta, 3, 0),
            json!({"action": "down_press", "brightness": 20, "action_brightness_delta": -100})
        );
        assert_eq!(
            with(default.clone(), 3, 0),
            json!({"action": "down_press", "brightness": 0, "action_brightness_delta": -35})
        );
        // the on and off buttons don't change it
        assert_eq!(with(default, 4, 0), json!({"action": "off_press"}));
    }

    #[test]
    fn recall_and_battery() {
        let reg = registry();
        let (def, dev) = rwl022(&reg);
        let recall = msg(
            "genScenes",
            "commandRecall",
            json!({"groupid": 0, "sceneid": 1}),
        );
        assert_eq!(convert(&reg, &def, &dev, recall)["action"], "recall_1");
        let battery = msg(
            "genPowerCfg",
            "attributeReport",
            json!({"batteryPercentageRemaining": 170}),
        );
        assert_eq!(convert(&reg, &def, &dev, battery)["battery"], 85);
    }

    /// The configure of philips.ts: binds on endpoint 1, the Signify write of genBasic 0x0031
    /// (BITMAP16 0x000b), reporting.batteryPercentageRemaining.
    #[test]
    fn configure() {
        let reg = registry();
        let (def, _) = rwl022(&reg);
        let steps = flat_configure(&def);
        let binds: Vec<String> = steps
            .iter()
            .filter_map(|a| match a {
                Action::Zcl(ZclAction::Bind { cluster, .. }) => Some(cluster.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            binds,
            [
                "genOnOff",
                "genLevelCtrl",
                "manuSpecificPhilips",
                "genPowerCfg"
            ]
        );
        let (cluster, (attribute, data_type, value), code) = write_of(&steps[4]);
        assert_eq!(
            (cluster, attribute.as_str(), *data_type, value, code),
            ("genBasic", "49", Some(0x19), &json!(11), Some(SIGNIFY))
        );
        let rest = format!("{:?}", &steps[5..]);
        assert!(
            rest.contains("batteryPercentageRemaining") && rest.contains("65000"),
            "{rest}"
        );
    }
}
