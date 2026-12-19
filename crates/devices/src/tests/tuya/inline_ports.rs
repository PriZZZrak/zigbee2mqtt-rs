//! What the herdsman fixture of the scripts with inline datapoint functions
//! (`../fixtures/inline_c4.json`) can't show: responders, timers, events, polls, pauses and the
//! exposes that depend on options. Expected values are read from herdsman-converters 26.139.0.

use serde_json::{Value as Json, json};

use super::super::herdsman_fixtures::action_json;
use super::*;

/// The actions as JSON: what the device is sent as the fixture has it (without
/// the sequence number), the rest by its name.
fn plain(def: &Definition, actions: &[Action]) -> Vec<Json> {
    actions
        .iter()
        .map(|a| match a {
            Action::Wait { ms } => json!({ "wait": ms }),
            Action::PublishBefore(p) => json!({ "publish": p }),
            Action::PublishState(p) => json!({ "publish_state": p }),
            Action::CancelTimers { key } => json!({ "cancel": key }),
            Action::Timer { key, ms, .. } => json!({"timer": key, "ms": ms}),
            Action::Optional(a) => json!({ "optional": plain(def, std::slice::from_ref(a)) }),
            Action::Try { actions, .. } => json!({ "try": plain(def, actions) }),
            Action::SetDeviceField {
                field: DeviceField::Meta(key),
                value,
                ..
            } => json!({"device_meta": key, "value": value}),
            a => action_json(def, a, false),
        })
        .collect()
}

fn dp(dp: u8, datatype: u8, bytes: &[u8]) -> Json {
    json!({
        "command": "manuSpecificTuya", "name": "dataRequest", "dps": [[dp, datatype, bytes]],
        "options": {"disableDefaultResponse": true},
    })
}

/// What a message publishes and what its responders do, for the device in `state`.
fn receive(
    reg: &Registry,
    (def, dev): (&Definition, &DeviceRecord),
    state: Json,
    m: &ZclMessage,
) -> (Json, Vec<Action>) {
    let state = data(state);
    let dev = Arc::new(dev.test_copy());
    let meta = Meta::new(def, &dev, reg.store(), &EMPTY, &state);
    let payload = reg.convert_from_zigbee(def, m, &meta);
    (Json::Object(payload), reg.respond(def, m, &meta))
}

fn events(
    reg: &Registry,
    (def, dev): (&Definition, &DeviceRecord),
    state: Json,
    event: DeviceEvent,
) -> Vec<Action> {
    let state = data(state);
    let dev = Arc::new(dev.test_copy());
    let meta = Meta::new(def, &dev, reg.store(), &EMPTY, &state);
    reg.event_actions(def, event, &meta)
}

/// What the only timer of `actions` does when it runs.
fn fire(reg: &Registry, def: &Definition, dev: &DeviceRecord, actions: &[Action]) -> Vec<Action> {
    let timers: Vec<&Action> = actions
        .iter()
        .filter_map(|a| match a {
            Action::Timer { action, .. } => Some(&**action),
            _ => None,
        })
        .collect();
    let [action] = timers[..] else {
        panic!("one timer: {actions:?}");
    };
    device_actions(reg, def, dev, &Payload::new(), action)
}

/// `energyMonitoring`: the last plausible reading stays in the device's `meta`.
#[test]
fn futurehome_keeps_the_last_energy() {
    let reg = registry();
    let (def, mut dev) = tuya(&reg, "TS0601", "_TZE200_4hbx5cvx");
    let m = |value| report(json!([value_dp(123, value)]));
    let (payload, actions) = receive(&reg, (&def, &dev), json!({}), &m(1234));
    assert_eq!(payload, json!({"energy": 12.34}));
    assert_eq!(
        plain(&def, &actions),
        [json!({"device_meta": "energy", "value": 12.34})]
    );
    dev.meta.insert("energy".into(), json!(12.34));
    let (payload, actions) = receive(&reg, (&def, &dev), json!({}), &m(100));
    assert_eq!(payload, json!({"energy": 12.34}));
    assert_eq!(
        plain(&def, &actions),
        [json!({"device_meta": "energy", "value": 12.34})]
    );
    let (payload, _) = receive(&reg, (&def, &dev), json!({}), &m(0));
    assert_eq!(payload, json!({"energy": 0}));
}

/// `GX03ValveState`: both timers get a first value, once.
#[test]
fn gx03_sends_the_first_timers() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE284_8zizsafo");
    let m = report(json!([enum_dp(104, 2), enum_dp(105, 1)]));
    let (payload, actions) = receive(&reg, (&def, &dev), json!({}), &m);
    assert_eq!(payload, json!({"state_1": "Closed", "state_2": "Auto"}));
    assert_eq!(
        plain(&def, &actions),
        [
            json!({"publish": {"timer_1": 5, "timer_2": 5}}),
            dp(13, 2, &[0, 0, 0, 5]),
            dp(14, 2, &[0, 0, 0, 5]),
            json!({"publish": {"countdown_1": 0}}),
        ]
    );
    let m = report(json!([enum_dp(105, 2)]));
    let (_, actions) = receive(&reg, (&def, &dev), json!({"timer_1": 7}), &m);
    assert_eq!(
        plain(&def, &actions),
        [json!({"publish": {"countdown_2": 0}})]
    );
}

/// Datapoint 114 out of 5 - 40 °C is corrected, at most every 2 s.
#[test]
fn ar331pro_corrects_the_override_temperature() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE284_nbv4tdaz");
    let mut other = dev.test_copy();
    other.ieee_addr = protocol::types::Ieee(0x0015_8d00_0765_4321);
    let sent = |dev, value| {
        let m = report(json!([value]));
        plain(&def, &receive(&reg, (&def, dev), json!({}), &m).1)
    };
    assert!(sent(&dev, value_dp(114, 215)).is_empty());
    assert_eq!(sent(&dev, value_dp(114, 20)), [dp(114, 2, &[0, 0, 0, 50])]);
    assert!(sent(&dev, value_dp(114, 20)).is_empty(), "within 2 s");
    // two bytes, little endian: 500
    assert_eq!(
        sent(&other, raw_dp(114, &[0xf4, 0x01])),
        [dp(114, 2, &[0, 0, 1, 0x90])]
    );
}

/// `wateringState`: the device reports a scheduled watering as ON only, so the time left is
/// counted down here, every minute.
#[test]
fn psbzs_a1_counts_a_scheduled_watering_down() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_htnnfasr");
    let dev = (&*def, &dev);
    // the slot of this minute, and of the next one in case the test runs into it
    let slot = |in_minutes: i64, timer: u32| {
        let at = chrono::Local::now() + chrono::Duration::minutes(in_minutes);
        json!({
            "state": "ON", "timer": timer, "pause": 5, "iterations": 2,
            "start_hour": chrono::Timelike::hour(&at), "start_minute": chrono::Timelike::minute(&at),
        })
    };
    let state = |watering: &str, time_left: u32, timer: u32| {
        json!({
            "schedule_mode": "WEEKDAY", "state": watering, "time_left": time_left,
            "schedule_slot_1": slot(0, timer), "schedule_slot_2": slot(1, timer),
        })
    };
    let on = || report(json!([bool_dp(1, true)]));
    let off = || report(json!([bool_dp(1, false)]));

    let receive = |state: Json, m: &ZclMessage| {
        let (payload, mut actions) = receive(&reg, dev, state, m);
        // without the clock of `forceTimeUpdates`
        actions.retain(|a| matches!(a, Action::Timer { .. } | Action::CancelTimers { .. }));
        (payload, actions)
    };

    // not scheduled: turned on by hand
    let mut manual = state("OFF", 0, 10);
    manual["schedule_mode"] = json!("OFF");
    let (payload, actions) = receive(manual, &on());
    assert_eq!(payload, json!({"state": "ON"}));
    assert!(actions.is_empty());

    let (payload, actions) = receive(state("OFF", 0, 10), &on());
    assert_eq!(payload, json!({"state": "ON", "time_left": 10}));
    assert_eq!(
        plain(&def, &actions),
        [
            json!({"cancel": "watering"}),
            json!({"timer": "watering", "ms": 60_000})
        ]
    );
    // the real clock hasn't moved: all 10 minutes are left, and the next minute's timer follows
    assert_eq!(
        plain(&def, &fire(&reg, &def, dev.1, &actions)),
        [
            json!({"timer": "watering", "ms": 60_000}),
            json!({"publish_state": {"time_left": 10}})
        ]
    );
    // the same state again changes nothing
    let (payload, actions) = receive(state("ON", 10, 10), &on());
    assert_eq!(payload, json!({"state": "ON"}));
    assert!(actions.is_empty());

    // the pause between two iterations
    let (payload, actions) = receive(state("ON", 1, 10), &off());
    assert_eq!(payload, json!({"state": "OFF", "time_left": 0}));
    assert_eq!(plain(&def, &actions), [json!({"cancel": "watering"})]);
    // the next iteration, without looking at the slots again
    let mut next = state("OFF", 0, 10);
    for slot in ["schedule_slot_1", "schedule_slot_2"] {
        next[slot]["state"] = json!("OFF");
    }
    let (payload, _) = receive(next, &on());
    assert_eq!(payload, json!({"state": "ON", "time_left": 10}));
    // turned on by hand while the time is left: the countdown ends
    let (payload, actions) = receive(state("OFF", 3, 10), &on());
    assert_eq!(payload, json!({"state": "ON"}));
    assert_eq!(plain(&def, &actions), [json!({"cancel": "watering"})]);
}

/// The frost guard is reset 10 s after the interview; a failure is ignored.
#[test]
fn psbzs_a1_resets_the_frost_lock() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_htnnfasr");
    let actions = events(
        &reg,
        (&def, &dev),
        json!({}),
        DeviceEvent::InterviewSuccessful,
    );
    let mut steps = vec![];
    for a in &actions {
        match a {
            Action::ForEachEndpoint { actions, .. } => steps.extend(plain(&def, actions)),
            a => steps.extend(plain(&def, std::slice::from_ref(a))),
        }
    }
    assert_eq!(
        steps,
        [
            json!({"wait": 10_000}),
            json!({"try": [dp(109, 1, &[0]), dp(108, 1, &[0])]}),
        ]
    );
}

/// `setupSpm01v25Polling` and the settings of datapoint 18, which are always sent together.
#[test]
fn spm01v2_5_polling_and_settings() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE204_iwn0gpzz");
    let dev = (&*def, &dev);
    let polling = |ms: u32| {
        [
            json!({"cancel": "query_interval"}),
            json!({"timer": "query_interval", "ms": ms}),
        ]
    };
    let query = json!({"optional": [{"command": "manuSpecificTuya", "name": "dataQuery"}]});

    let settings = |duration: u16| {
        let [high, low] = duration.to_be_bytes();
        let bytes = [
            1, 1, 0, 60, 3, 1, 0, 253, 4, 0, 0, 180, 7, 1, 0, 0, 8, 1, high, low, 9, 0, 0, 0,
        ];
        dp(18, 0, &bytes)
    };
    // without a poll yet, any setting starts it
    let r = set(&reg, dev, "over_current_alarm", json!("ON")).unwrap();
    assert_eq!(
        plain(&def, &r.actions),
        [&polling(10_000)[..], &[settings(30)]].concat()
    );
    let r = set(&reg, dev, "over_current_alarm", json!("ON")).unwrap();
    assert_eq!(plain(&def, &r.actions), [settings(30)]);
    // the poll takes the duration, the device at least 30 s
    for (seconds, poll_ms, sent) in [(12, 12_000, 30), (1, 5000, 30), (9999, 3_600_000, 3600)] {
        let r = set(&reg, dev, "data_report_duration", json!(seconds)).unwrap();
        assert_eq!(
            plain(&def, &r.actions),
            [&polling(poll_ms)[..], &[settings(sent)]].concat()
        );
    }

    let state = json!({"data_report_duration": 20});
    let actions = events(&reg, dev, state.clone(), DeviceEvent::Start);
    assert_eq!(plain(&def, &actions), polling(20_000));
    assert_eq!(
        plain(&def, &fire(&reg, &def, dev.1, &actions)),
        [
            json!({"timer": "query_interval", "ms": 20_000}),
            query.clone()
        ]
    );
    let actions = events(&reg, dev, state, DeviceEvent::Announce);
    assert_eq!(
        plain(&def, &actions),
        [&polling(20_000)[..], &[query]].concat()
    );
    // the oldest version answers to a datapoint instead
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_iwn0gpzz");
    let actions = events(&reg, (&def, &dev), json!({}), DeviceEvent::Announce);
    assert_eq!(
        plain(&def, &actions)[2],
        json!({"optional": [dp(35, 4, &[1])]})
    );
}

/// The backlight datapoint every 30 minutes, twice, or the device stops updating.
#[test]
fn ble_yl01_backlight_poll() {
    let reg = registry();
    let (def, _) = tuya(&reg, "TS0601", "_TZE200_v1jqz5cy");
    let poll = def
        .poll
        .iter()
        .find(|p| p.interval_secs == 1800)
        .expect("poll");
    let backlight = dp(105, 2, &[0; 4]);
    assert_eq!(
        plain(&def, &poll.actions),
        [backlight.clone(), json!({"wait": 2000}), backlight]
    );
    let seq = |a: &Action| command_of(a).2[0];
    assert_eq!((seq(&poll.actions[0]), seq(&poll.actions[2])), (1, 0));
}

/// The thermostat turns on at the second ON, 220 ms later.
#[test]
fn ae_720k_sends_on_twice() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE284_mul9abs3");
    let r = set(&reg, (&def, &dev), "state", json!("ON")).unwrap();
    let on = dp(1, 1, &[1]);
    assert_eq!(
        plain(&def, &r.actions),
        [on.clone(), json!({"wait": 220}), on]
    );
    let r = set(&reg, (&def, &dev), "state", json!("off")).unwrap();
    assert_eq!(plain(&def, &r.actions), [dp(1, 1, &[0])]);
    assert_eq!(r.state, data(json!({"state": "OFF"})));
}

/// `tuya.tz.TS0224`: the volume is a 24 bit value.
#[test]
fn ts0224_light_and_volume() {
    let reg = registry();
    let dev = device("TS0224");
    let def = reg.find_device(&dev).expect("TS0224");
    let run = |key: &str, value: Json| set(&reg, (&def, &dev), key, value);
    let r = run("light", json!("On")).unwrap();
    let (cluster, id, _) = command_of(&r.actions[0]);
    assert_eq!((cluster, id), ("genOnOff", 1));
    assert_eq!(r.state, data(json!({"light": "On"})));
    let r = run("volume", json!("medium")).unwrap();
    assert_eq!(
        write_of(&r.actions[0]),
        ("ssIasWd", &("2".to_string(), Some(0x0a), json!(30)), None)
    );
    assert_eq!(r.state, data(json!({"volume": "medium"})));
    let r = run("duration", json!(60)).unwrap();
    assert!(r.actions.is_empty());
    assert_eq!(r.state, data(json!({"duration": 60})));
    let e = run("volume", json!("loud")).unwrap_err().to_string();
    assert!(
        e.contains("'loud' not allowed, choose between: mute,low,medium,high"),
        "{e}"
    );
}

/// `tzLocal.zc301`: STOP isn't waited for and refused for groups, as the settings are.
#[test]
fn zc301_commands() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS030F", "_TZ3210_hs01bacp");
    let r = set(&reg, (&def, &dev), "state", json!("stop")).unwrap();
    let [Action::Zcl(ZclAction::Command(stop))] = &r.actions[..] else {
        panic!("{:?}", r.actions);
    };
    assert_eq!(wire(stop), (2, vec![]));
    assert!(stop.disable_response && !stop.disable_default_response);
    assert_eq!(r.state, data(json!({"state": "STOP"})));
    // the state and position come from the device
    let r = set(&reg, (&def, &dev), "state", json!("OPEN")).unwrap();
    assert_eq!(command_of(&r.actions[0]).1, 0);
    assert!(r.state.is_empty());
    let r = set(&reg, (&def, &dev), "position", json!(30)).unwrap();
    let (cluster, id, payload) = command_of(&r.actions[0]);
    assert_eq!(
        (cluster, id, payload),
        ("closuresWindowCovering", 5, &[70][..])
    );
    assert!(r.state.is_empty());

    let dev = Arc::new(dev.test_copy());
    let group = GroupMeta::default();
    for (key, value, error) in [
        ("state", "STOP", "ZC301 STOP does not support groups"),
        (
            "calibration",
            "up_start",
            "ZC301 calibration does not support groups",
        ),
        (
            "charge_led_switch",
            "ON",
            "ZC301 configuration does not support groups",
        ),
    ] {
        let message = data(json!({ key: value }));
        let meta = Meta::new(&def, &dev, reg.store(), &EMPTY, &EMPTY)
            .for_set(&message)
            .with_target(ConvertTarget::Group(&group));
        let index = reg.find_converter(&def, key).unwrap();
        let e = reg
            .run_set(&def, index, key, &json!(value), &meta)
            .unwrap_err()
            .to_string();
        assert!(e.contains(error), "{e}");
    }
}

/// `tzLocal.m9pro_group_id`: one command with the groups of all switches.
#[test]
fn m9pro_groups_of_the_switches() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE284_iwyqtclw");
    let dev = with_endpoints(dev, &[(1, &[], &[])]);
    let state = data(json!({"group_id_l1": 5, "state_l1": "ON"}));
    let message = data(json!({"group_id_l3": 300}));
    let (r, routed) =
        set_routed_with(&reg, &def, &dev, None, &state, &message, "group_id_l3").unwrap();
    assert_eq!(routed.endpoint_name.as_deref(), Some("l3"));
    // a command of the custom cluster `tuyaBase` adds
    let (cluster, id, payload) = command_in(&def, &r.actions[0]);
    assert_eq!((cluster, id), ("genGroups", 0xf0));
    // the number of zones, then the group (little endian) and number of each
    assert_eq!(payload, [2, 5, 0, 1, 0x2c, 1, 3]);
    assert_eq!(r.state, data(json!({"group_id": 300})));
}

/// `tzLocal.zg204_attr` and the battery's reporting.
#[test]
fn zg_204z_settings() {
    let reg = registry();
    let dev = device("ZG-204Z");
    let def = reg.find_device(&dev).expect("ZG-204Z");
    let run = |key: &str, value: Json| set(&reg, (&def, &dev), key, value);
    let r = run("sensitivity", json!("high")).unwrap();
    let sensitivity = (
        "currentZoneSensitivityLevel".to_string(),
        Some(0x20),
        json!(2),
    );
    assert_eq!(write_of(&r.actions[0]), ("ssIasZone", &sensitivity, None));
    assert!(r.state.is_empty());
    let r = run("keep_time", json!(120)).unwrap();
    assert_eq!(
        write_of(&r.actions[0]),
        (
            "ssIasZone",
            &("61441".to_string(), Some(0x20), json!(2)),
            None
        )
    );
    let meta_dev = Arc::new(dev.test_copy());
    let meta = Meta::new(&def, &meta_dev, reg.store(), &EMPTY, &EMPTY).for_set(&EMPTY);
    assert_eq!(
        reg.convert_get(&def, "keep_time", &meta).unwrap(),
        [native_read(
            "ssIasZone",
            &["currentZoneSensitivityLevel", "61441", "zoneStatus"]
        )]
    );
    let reported: Vec<_> = flat_configure(&def)
        .into_iter()
        .filter_map(|a| match a {
            Action::Zcl(ZclAction::ConfigureReporting { cluster, items, .. }) => {
                Some((cluster, items[0].attribute.clone()))
            }
            _ => None,
        })
        .collect();
    assert!(
        reported.contains(&("genPowerCfg".into(), "batteryPercentageRemaining".into()))
            && reported.contains(&("genPowerCfg".into(), "batteryVoltage".into())),
        "{reported:?}"
    );
}

/// `configure` writes datapoints, after the magic packet of `tuyaBase`.
#[test]
fn configure_sends_datapoints() {
    let reg = registry();
    for (manufacturer, expected) in [
        ("_TZE200_lu01t0zl", vec![dp(105, 4, &[0])]),
        (
            "_TZE204_izy1g1mb",
            vec![dp(107, 1, &[1]), dp(108, 1, &[1]), dp(112, 1, &[0])],
        ),
    ] {
        let (def, _) = tuya(&reg, "TS0601", manufacturer);
        let sent: Vec<Action> = flat_configure(&def)
            .into_iter()
            .filter(|a| matches!(a, Action::Zcl(ZclAction::Command(_))))
            .collect();
        assert_eq!(plain(&def, &sent), expected, "{manufacturer}");
    }
}

/// `expose_device_state` and `control_sequence_of_operation` change the exposes.
#[test]
fn exposes_depend_on_options() {
    let reg = registry();
    for (model, manufacturer) in [
        ("BAC-002-ALZB", "_TZE200_dzuqwsyg"),
        ("TYBAC-006", "_TZE204_mpbki2zm"),
    ] {
        let (def, dev) = tuya(&reg, "TS0601", manufacturer);
        assert_eq!(def.model, model);
        let exposes = |options: Json| {
            let options = data(options);
            serde_json::to_value(def.exposes_for_with(Some(&dev), &options)).unwrap()
        };
        let modes = |exposes: &Json| exposes.to_string().contains("\"heat\"");
        let plain = exposes(json!({}));
        assert!(
            !names(&plain).contains(&"switch") && modes(&plain),
            "{model}"
        );
        let with_state = exposes(json!({"expose_device_state": true}));
        assert_eq!(
            with_state.as_array().unwrap().len(),
            plain.as_array().unwrap().len() + 1,
            "{model}"
        );
        // herdsman's TYBAC-006 works the modes out but doesn't use them
        let cooling = exposes(json!({"control_sequence_of_operation": "cooling_only"}));
        assert_eq!(modes(&cooling), model == "TYBAC-006", "{model}");
    }
}
