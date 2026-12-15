//! Sygonix SY-6872860 (definitions/sygonix/sy_6872860.rhai), a Tuya tubular motor: the
//! favorite position kept in the store (sygonix.ts `globalStore`), the wrapped datapoints
//! `convertSet` / `convertGet`, and the `onEvent` closure. Expected values follow sygonix.ts of
//! herdsman-converters 26.139.0.

use super::*;

const MANUFACTURER: &str = "_TZE284_hva0ao7p";

/// `convertSet` of `message` (its first key routes it) with these device options.
fn set_opts(
    reg: &Registry,
    (def, dev): (&Definition, &DeviceRecord),
    options: Json,
    message: Json,
) -> anyhow::Result<SetResult> {
    let (message, options, state) = (data(message), data(options), Payload::new());
    let dev = &Arc::new(dev.test_copy());
    let meta = Meta::new(def, dev, reg.store(), &options, &state).for_set(&message);
    let (key, value) = message.iter().next().expect("a key");
    let index = reg.find_converter(def, key).expect("converter");
    Ok(reg.run_set(def, index, key, value, &meta)?)
}

#[test]
fn sy_6872860_reports() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", MANUFACTURER);
    assert_eq!(def.model, "SY-6872860");
    let inverted = || json!({"invert_cover": true});
    let state = |dp: Json| convert(&reg, &def, &dev, report(json!([dp])));
    assert_eq!(state(enum_dp(1, 0)), json!({"motor_state": "opening"}));
    assert_eq!(
        convert_with(&reg, &def, &dev, inverted(), report(json!([enum_dp(1, 0)]))),
        json!({"motor_state": "closing"})
    );
    // DP 3 reports the position, and the state derived from it
    assert_eq!(
        state(value_dp(3, 30)),
        json!({"position": 30, "state": "OPEN"})
    );
    assert_eq!(
        state(value_dp(3, 0)),
        json!({"position": 0, "state": "CLOSE"})
    );
    assert_eq!(
        convert_with(
            &reg,
            &def,
            &dev,
            inverted(),
            report(json!([value_dp(3, 100)]))
        ),
        json!({"position": 0, "state": "CLOSE"})
    );
    assert_eq!(state(enum_dp(5, 1)), json!({"motor_direction": "reversed"}));
    assert_eq!(state(value_dp(10, 41_000)), json!({"travel_time": 41_000}));
    assert_eq!(state(value_dp(13, 87)), json!({"battery": 87}));
    assert_eq!(state(enum_dp(16, 1)), json!({"cover_limit": "down"}));
    assert_eq!(state(value_dp(19, 40)), json!({"favorite_position": 40}));
}

/// `goto_favorite` sends the favorite position the motor reported (DP 19) as the position
/// (DP 2); a request changing the favorite, the limits or the direction, and a query of the
/// position, forget it.
#[test]
fn sy_6872860_goto_favorite() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", MANUFACTURER);
    let def = (&*def, &dev);
    let recall = || set(&reg, def, "goto_favorite", json!("recall"));
    let error = |r: anyhow::Result<SetResult>| r.unwrap_err().to_string();
    let report_favorite = |value| convert(&reg, def.0, &dev, report(json!([value_dp(19, value)])));

    let e = error(recall());
    assert!(
        e.contains("Favorite position has not been reported; query the current position first"),
        "{e}"
    );
    report_favorite(40);
    let r = recall().unwrap();
    assert_eq!(frames(&r.actions), [vec![2, 2, 0, 4, 0, 0, 0, 40]]);
    // optimistic: false
    assert!(r.state.is_empty());
    let e = error(set(&reg, def, "goto_favorite", json!("go")));
    assert!(e.contains("goto_favorite must be 'recall'"), "{e}");

    // a limit is saved: the favorite is forgotten before the datapoint is sent
    let r = set(&reg, def, "cover_limit", json!("up")).unwrap();
    assert_eq!(frames(&r.actions), [vec![16, 4, 0, 1, 0]]);
    assert!(error(recall()).contains("has not been reported"));

    // forgotten first, also when the message recalls it
    report_favorite(40);
    let message = json!({"goto_favorite": "recall", "motor_direction": "normal"});
    let e = error(set_opts(&reg, def, json!({}), message));
    assert!(e.contains("has not been reported"), "{e}");

    // 0 is unset
    report_favorite(0);
    let e = error(recall());
    assert!(
        e.contains(
            "Favorite position is unset or invalid; the motor must report an integer from 1 to 100"
        ),
        "{e}"
    );

    // the get of the position forgets it and asks for every datapoint (dataQuery)
    report_favorite(40);
    let meta_dev = Arc::new(dev.test_copy());
    let empty = Payload::new();
    let meta = Meta::new(def.0, &meta_dev, reg.store(), &empty, &empty).for_set(&empty);
    let actions = reg.convert_get(def.0, "position", &meta).unwrap();
    assert_eq!(
        actions.iter().map(command_of).collect::<Vec<_>>(),
        [("manuSpecificTuya", 0x03, &[][..])]
    );
    assert!(error(recall()).contains("has not been reported"));
    let e = reg
        .convert_get(def.0, "battery", &meta)
        .unwrap_err()
        .to_string();
    assert!(e.contains("Getting 'battery' is not supported"), "{e}");
}

/// The state and position datapoints, inverted with `invert_cover`; not optimistic.
#[test]
fn sy_6872860_cover() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", MANUFACTURER);
    let def = (&*def, &dev);
    let sent = |options: Json, message: Json| {
        let r = set_opts(&reg, def, options, message).unwrap();
        assert!(r.state.is_empty());
        frames(&r.actions)
    };
    assert_eq!(
        sent(json!({}), json!({"state": "CLOSE"})),
        [vec![1, 4, 0, 1, 2]]
    );
    assert_eq!(
        sent(json!({"invert_cover": true}), json!({"state": "CLOSE"})),
        [vec![1, 4, 0, 1, 0]]
    );
    assert_eq!(
        sent(json!({"invert_cover": true}), json!({"state": "STOP"})),
        [vec![1, 4, 0, 1, 1]]
    );
    assert_eq!(
        sent(json!({"invert_cover": true}), json!({"position": 30})),
        [vec![2, 2, 0, 4, 0, 0, 0, 70]]
    );
}

/// `onEvent`: start and announce forget the favorite; start asks for every datapoint, failures
/// ignored; tuyaBase's `queryOnDeviceAnnounce` asks on announce.
#[test]
fn sy_6872860_events() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", MANUFACTURER);
    let recall = || set(&reg, (&def, &dev), "goto_favorite", json!("recall"));
    let dev_arc = Arc::new(dev.test_copy());
    let empty = Payload::new();
    let meta = Meta::new(&def, &dev_arc, reg.store(), &empty, &empty);
    let steps = |event| {
        convert(&reg, &def, &dev, report(json!([value_dp(19, 40)])));
        assert!(recall().is_ok());
        let actions = reg.event_actions(&def, event, &meta);
        assert!(recall().is_err(), "{event:?} forgets the favorite");
        actions
    };
    let query = ("manuSpecificTuya", 0x03, &[][..]);
    let [Action::Optional(start)] = &steps(DeviceEvent::Start)[..] else {
        panic!("an optional query at start");
    };
    assert_eq!(command_of(start), query);
    let announce = steps(DeviceEvent::Announce);
    assert_eq!(announce.iter().map(command_of).collect::<Vec<_>>(), [query]);
}
