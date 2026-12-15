//! Remotes whose scripts keep state between messages (`store_get` / `store_put`, `date_now`):
//! EchoStar SAGE206612, Securifi B01M7Y8BP9, Müller Licht MLI-404011/MLI-404049, Candeo
//! C-RFZB-HUB and C-ZB-SR5BR, Leedarson 6ARCZABZH, EGLO 99099. Expected values follow their
//! herdsman-converters 26.139.0 converters.

use std::collections::HashMap;

use serde_json::{Value as Json, json};

use super::*;
use crate::StoreScope;

pub(super) fn def_dev(
    reg: &Registry,
    model_id: &str,
    manufacturer: &str,
    model: &str,
) -> (Arc<Definition>, DeviceRecord) {
    let dev = tuya_device(model_id, manufacturer);
    (def_of(reg, &dev, model), dev)
}

/// The converters' payload and the responders' actions for `m`, with these device options.
pub(super) fn run(
    reg: &Registry,
    (def, dev): (&Definition, &DeviceRecord),
    options: Json,
    m: &ZclMessage,
) -> (Json, Vec<Action>) {
    let options = data(options);
    let dev = Arc::new(dev.test_copy());
    let meta = Meta::new(def, &dev, reg.store(), &options, &EMPTY);
    let payload = reg.convert_from_zigbee(def, m, &meta);
    (Json::Object(payload), reg.respond(def, m, &meta))
}

/// Moves the times a script stored under `key` (a number or a list of them) `ms` into the
/// past, as if that much time went by.
pub(super) fn age(reg: &Registry, dev: &DeviceRecord, key: &str, ms: i64) {
    let scope = StoreScope::Device(dev.ieee_addr);
    reg.store().with_in(
        &scope,
        "script",
        |v: &mut HashMap<String, rhai::Dynamic>| {
            let value = v.get_mut(key).expect("a stored value");
            if let Ok(t) = value.as_int() {
                *value = (t - ms).into();
            } else {
                let times: rhai::Array = value.clone().into_array().expect("times");
                let times: rhai::Array = times
                    .into_iter()
                    .map(|t| (t.as_int().expect("a time") - ms).into())
                    .collect();
                *value = times.into();
            }
        },
    );
}

fn timer(key: &str, ms: u64, payload: Json) -> Action {
    Action::Timer {
        key: key.into(),
        ms,
        action: Box::new(Action::PublishState(data(payload))),
    }
}

fn cancel(key: &str) -> Action {
    Action::CancelTimers { key: key.into() }
}

/// The doorbell publishes the first press, then only when more than four were within 28 s.
#[test]
fn sage206612_presses_within_28_s() {
    let reg = registry();
    let dev = device("   Bell");
    let def = def_of(&reg, &dev, "SAGE206612");
    let press = |t: &str| convert(&reg, &def, &dev, msg("genOnOff", t, json!({})));
    assert_eq!(press("commandOn"), json!({"action": "bell1"}));
    for _ in 0..4 {
        assert_eq!(press("commandOff"), json!({}));
    }
    assert_eq!(press("commandOff"), json!({"action": "bell2"}));
    // all six are older than 28 s: a new first press
    age(&reg, &dev, "action_1", 28_000);
    assert_eq!(press("commandOff"), json!({"action": "bell2"}));
    assert_eq!(press("commandOn"), json!({}));
}

/// A press within 100 ms of the last published one is the button's duplicate.
#[test]
fn b01m7y8bp9_drops_duplicates() {
    let reg = registry();
    let dev = device("ZB2-BU01");
    let def = def_of(&reg, &dev, "B01M7Y8BP9");
    let arm = |mode: i64| {
        convert(
            &reg,
            &def,
            &dev,
            msg("ssIasAce", "commandArm", json!({"armmode": mode})),
        )
    };
    assert_eq!(arm(3), json!({"action": "single"}));
    assert_eq!(arm(0), json!({}));
    age(&reg, &dev, "since_1", 101);
    assert_eq!(arm(0), json!({"action": "double"}));
    age(&reg, &dev, "since_1", 101);
    // not in the lookup: nothing, and the time isn't taken
    assert_eq!(arm(1), json!({}));
    assert_eq!(arm(2), json!({"action": "long"}));
}

#[test]
fn mli_404011_color_temperature_direction_and_scenes() {
    let reg = registry();
    let dev = device("ZBT-Remote-ALL-RGBW");
    let def = def_of(&reg, &dev, "MLI-404011/MLI-404049");
    let temp = |t: i64| {
        let m = msg(
            "lightingColorCtrl",
            "commandMoveToColorTemp",
            json!({"colortemp": t, "transtime": 3}),
        );
        convert(&reg, &def, &dev, m)["action_color_temperature_direction"].clone()
    };
    // the first is compared with itself; 370 and 555 are down, 153 up
    assert_eq!(temp(250), "down");
    assert_eq!(temp(200), "up");
    assert_eq!(temp(370), "down");
    assert_eq!(temp(370), "down");
    assert_eq!(temp(153), "up");
    assert_eq!(temp(153), "up");
    let m = msg(
        "lightingColorCtrl",
        "commandMoveToColorTemp",
        json!({"colortemp": 300, "transtime": 3}),
    );
    assert_eq!(
        convert(&reg, &def, &dev, m),
        json!({"action": "color_temperature_move", "action_color_temperature": 300,
               "action_transition_time": 3, "action_color_temperature_direction": "down"})
    );
    let m = msg("genBasic", "write", json!({"16389": 4}));
    assert_eq!(convert(&reg, &def, &dev, m), json!({"action": "scene_4"}));
}

/// Without `actions` (or `single`) each report is a single press; otherwise each press
/// replaces the timer, which publishes the count when it is enabled.
#[test]
fn c_rfzb_hub_multi_press() {
    let reg = registry();
    let (def, dev) = def_dev(&reg, "C-RFZB-HUB", "Candeo", "C-RFZB-HUB");
    let td = (&*def, &dev);
    let report = || msg("genOnOff", "attributeReport", json!({"onOff": 1}));
    assert_eq!(
        run(&reg, td, json!({}), &report()),
        (json!({"action": "button_1_single_pressed"}), vec![])
    );
    let options = json!({"actions": "single, double & triple", "timeout": 800});
    let press = |options: &Json| run(&reg, td, options.clone(), &report());
    let pressed = |n: &str| json!({"action": format!("button_1_{n}_pressed")});
    assert_eq!(
        press(&options),
        (
            json!({}),
            vec![
                cancel("button_1"),
                timer("button_1", 800, pressed("single"))
            ]
        )
    );
    assert_eq!(
        press(&options).1[1],
        timer("button_1", 800, pressed("double"))
    );
    assert_eq!(
        press(&options).1[1],
        timer("button_1", 800, pressed("triple"))
    );
    // a fourth press isn't enabled: the timer is only cancelled
    assert_eq!(press(&options).1, vec![cancel("button_1")]);
    // after the timer's time a press starts a new count; the timeout defaults to 1000 ms
    age(&reg, &dev, "deadline_1", 800);
    let options = json!({"actions": "single & double"});
    assert_eq!(
        press(&options).1[1],
        timer("button_1", 1000, pressed("single"))
    );
    // a repeated transaction counts once
    let m = report();
    run(&reg, td, options.clone(), &m);
    assert_eq!(run(&reg, td, options, &m), (json!({}), vec![]));
}

#[test]
fn c_zb_sr5br_buttons_and_ring() {
    let reg = registry();
    let (def, dev) = def_dev(&reg, "C-ZB-SR5BR", "Candeo", "C-ZB-SR5BR");
    let td = (&*def, &dev);
    let actions = |fields: [i64; 4]| {
        let [field1, field2, field3, field4] = fields;
        let data = json!({"field1": field1, "field2": field2, "field3": field3, "field4": field4});
        let m = msg(
            "candeoRotaryRemoteControl",
            "commandRotaryRemoteControl",
            data,
        );
        let (payload, steps) = run(&reg, td, json!({}), &m);
        assert_eq!(payload, json!({}));
        steps
            .into_iter()
            .map(|a| match a {
                Action::PublishBefore(p) => p["action"].as_str().unwrap().to_string(),
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(actions([1, 0, 4, 2]), ["button_3_double_click"]);
    assert_eq!(actions([1, 0, 16, 3]), ["centre_button_hold"]);
    assert!(actions([1, 0, 3, 2]).is_empty());
    // a rotation before the first stop isn't published, but its direction is kept
    assert!(actions([3, 1, 1, 1]).is_empty());
    assert_eq!(actions([3, 0, 2, 0]), ["stopped_rotating_right"]);
    assert_eq!(
        actions([3, 2, 1, 3]),
        [
            "started_rotating_left",
            "continued_rotating_left",
            "continued_rotating_left"
        ]
    );
    assert_eq!(
        actions([3, 2, 3, 2]),
        ["continued_rotating_left", "continued_rotating_left"]
    );
    assert_eq!(actions([3, 2, 2, 0]), ["stopped_rotating_left"]);
}

#[test]
fn leedarson_6arczabzh_sequences() {
    let reg = registry();
    let dev = device("ZBT-CCTSwitch-D0001");
    let def = def_of(&reg, &dev, "6ARCZABZH");
    let conv =
        |cluster: &str, t: &str, data: Json| convert(&reg, &def, &dev, msg(cluster, t, data));
    let level = |l: i64| {
        conv(
            "genLevelCtrl",
            "commandMoveToLevel",
            json!({"level": l, "transtime": 5}),
        )
    };
    // `level > undefined` is false
    assert_eq!(
        level(100),
        json!({"action": "brightness_down", "action_brightness": 100, "action_transition": 0.5,
               "brightness": 100, "transition": 0.5})
    );
    assert_eq!(level(150)["action"], "brightness_up");
    // a release without a hold: direction and duration undefined
    let stop = conv("genLevelCtrl", "commandStop", json!({}));
    assert_eq!(stop["action"], "brightness_undefined_release");
    assert_eq!(stop["duration"], Json::Null);
    let hold = conv(
        "genLevelCtrl",
        "commandMove",
        json!({"movemode": 1, "rate": 20}),
    );
    assert_eq!(
        hold,
        json!({"action": "brightness_down_hold", "rate": 20, "action_rate": 20})
    );
    age(&reg, &dev, "start_1", 1500);
    let release = conv("genLevelCtrl", "commandStop", json!({}));
    assert_eq!(release["action"], "brightness_down_release");
    assert!(
        (1500..2500).contains(&release["duration"].as_i64().unwrap()),
        "{release}"
    );
    // button 4: a level command with on/off, then a colour temperature one (next transaction)
    let start = conv(
        "genLevelCtrl",
        "commandMoveToLevelWithOnOff",
        json!({"level": 77, "transtime": 0}),
    );
    assert_eq!(start.get("action"), None);
    let temp = |t: i64| {
        conv(
            "lightingColorCtrl",
            "commandMoveToColorTemp",
            json!({"colortemp": t, "transtime": 10}),
        )
    };
    assert_eq!(
        temp(250),
        json!({"action": "recall", "brightness": 77, "action_brightness": 77, "color_temp": 250,
               "transition": 1, "action_color_temp": 250, "action_transition": 1})
    );
    // button 3 then steps the colour temperature
    assert_eq!(temp(300)["action"], "colortemp_down");
    assert_eq!(temp(350)["action"], "colortemp_up");
    let hold = conv(
        "lightingColorCtrl",
        "commandMoveColorTemp",
        json!({"movemode": 3, "rate": 9}),
    );
    assert_eq!(hold["action"], "colortemp_down_hold");
    let release = conv(
        "lightingColorCtrl",
        "commandMoveColorTemp",
        json!({"movemode": 0, "rate": 0}),
    );
    assert_eq!(release["action"], "colortemp_down_release");
}

/// The spurious `on` within 500 ms of another action is dropped; actions carry
/// `groupID - 32777`.
#[test]
fn eglo_99099_filters_the_spurious_on() {
    let reg = registry();
    let dev = device("ERCU_3groups_Zm");
    let def = def_of(&reg, &dev, "99099");
    let grouped = |m: ZclMessage| {
        convert(
            &reg,
            &def,
            &dev,
            ZclMessage {
                group_id: 32778,
                ..m
            },
        )
    };
    let on = || grouped(msg("genOnOff", "commandOn", json!({})));
    assert_eq!(on(), json!({"action": "on", "action_group": 1}));
    let step = msg(
        "lightingColorCtrl",
        "commandStepColorTemp",
        json!({"stepmode": 1, "stepsize": 30}),
    );
    assert_eq!(
        grouped(step),
        json!({"action": "color_temperature_step_down", "action_color_temperature_delta": 30,
               "action_group": 1})
    );
    assert_eq!(on(), json!({}));
    age(&reg, &dev, "last_non_on_action_1", 500);
    assert_eq!(on()["action"], "on");
    // awox_colors, wrapped
    let red = grouped(raw_msg("lightingColorCtrl", &[17, 0, 48, 0, 254, 8, 0]));
    assert_eq!(red, json!({"action": "red", "action_group": 1}));
    assert_eq!(on(), json!({}));
    let other = grouped(raw_msg("lightingColorCtrl", &[17, 0, 48, 0, 1, 8, 0]));
    assert_eq!(other, json!({}));
    let off = grouped(msg("genOnOff", "commandOff", json!({})));
    assert_eq!(off, json!({"action": "off", "action_group": 1}));
    let recall = grouped(msg(
        "genScenes",
        "commandStore",
        json!({"sceneid": 2, "groupid": 0}),
    ));
    assert_eq!(
        recall,
        json!({"action": "recall_2_long", "action_group": 1})
    );
}
