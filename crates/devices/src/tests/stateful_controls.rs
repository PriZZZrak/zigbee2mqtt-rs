//! Remotes, locks and controllers whose scripts keep state between messages or answer the
//! device: Bosch BHI-US, Namron 4512793, Onesti NimlyCodePRO, Ensystec Leak Protect. Expected
//! values follow their herdsman-converters 26.139.0 converters.

use serde_json::{Value as Json, json};

use super::stateful_buttons::{def_dev, run};
use super::*;

/// The command inside an [`Action::Optional`] (herdsman's `.catch(() => {})`).
fn optional_command(a: &Action) -> &ZclCommand {
    match a {
        Action::Optional(a) => match &**a {
            Action::WithOptions { action, .. } => match &**action {
                ZclAction::Command(c) => c,
                other => panic!("not a command: {other:?}"),
            },
            Action::Zcl(ZclAction::Command(c)) => c,
            other => panic!("not a command: {other:?}"),
        },
        other => panic!("not optional: {other:?}"),
    }
}

/// A released button is confirmed with the `led_response` pattern; a long press publishes once
/// until it is released; a repeated sequence number is dropped.
#[test]
fn bhi_us_buttons() {
    let reg = registry();
    let (def, dev) = def_dev(&reg, "RBSH-US4BTN-ZB-EU", "Bosch", "BHI-US");
    let press = |options: Json, seq: u8, button: u8, long: u8, duration: u16| {
        let [lo, hi] = duration.to_le_bytes();
        let m = raw_msg(
            "boschSpecific",
            &[0x09, 0x10, 0x00, seq, button, long, lo, hi],
        );
        run(&reg, (&def, &dev), options, &m)
    };
    let (state, actions) = press(json!({}), 1, 0, 0, 0);
    assert_eq!(state, json!({"action": "button_top_left_release"}));
    let c = optional_command(&actions[0]);
    assert_eq!(
        (c.cluster.as_str(), &c.command),
        (
            "boschSpecific",
            &CommandKey::Name("confirmButtonPressed".into())
        )
    );
    assert_eq!(
        c.payload,
        CommandPayload::Params(data(json!({"data": [0x30, 0xff, 0, 0, 1, 2, 1, 0, 1]})))
    );
    // the same sequence number again
    assert_eq!(press(json!({}), 1, 0, 0, 0), (json!({}), vec![]));
    let (state, actions) = press(json!({}), 2, 1, 1, 5);
    assert_eq!(
        (state, actions),
        (json!({"action": "button_top_right_longpress"}), vec![])
    );
    assert_eq!(press(json!({}), 3, 1, 1, 10), (json!({}), vec![]));
    let options = json!({"led_response": "ff0000000102010003"});
    let (state, actions) = press(options, 4, 1, 1, 0);
    assert_eq!(
        state,
        json!({"action": "button_top_right_longpress_release"})
    );
    assert_eq!(
        optional_command(&actions[0]).payload,
        CommandPayload::Params(data(json!({"data": [0xff, 0, 0, 0, 1, 2, 1, 0, 3]})))
    );
    // a pattern of the wrong length falls back to the default one
    let (_, actions) = press(json!({"led_response": "ff00"}), 5, 2, 0, 0);
    assert_eq!(
        optional_command(&actions[0]).payload,
        CommandPayload::Params(data(json!({"data": [0x30, 0xff, 0, 0, 1, 2, 1, 0, 1]})))
    );
}

/// The LED patterns are octet strings of 9 bytes, written and reported as hex.
#[test]
fn bhi_us_led_config() {
    let reg = registry();
    let (def, dev) = def_dev(&reg, "RBSH-US4BTN-ZB-EU", "Bosch", "BHI-US");
    let set = |value: &str| {
        set_with(
            &reg,
            &def,
            &dev,
            json!({}),
            json!({"config_led_top_left_press": value}),
            "config_led_top_left_press",
        )
    };
    let r = set("ff1493000104010001").unwrap();
    assert_eq!(
        Json::Object(r.state),
        json!({"config_led_top_left_press": "ff1493000104010001"})
    );
    let Action::WithOptions { action, .. } = &r.actions[0] else {
        panic!("Bosch's options: {:?}", r.actions);
    };
    let ZclAction::Write {
        attributes,
        manufacturer_code,
        ..
    } = &**action
    else {
        panic!("a write: {action:?}");
    };
    assert_eq!(
        (&attributes[0], *manufacturer_code),
        (
            &(
                "16".into(),
                Some(0x41),
                json!([0xff, 0x14, 0x93, 0, 1, 4, 1, 0, 1])
            ),
            Some(0x1209)
        )
    );
    assert!(
        set("ff14")
            .unwrap_err()
            .to_string()
            .contains("Invalid configuration length: 2 (should be 9)")
    );
    let report = msg(
        "boschSpecific",
        "readResponse",
        json!({"32": [0xff, 0x42, 0, 0, 5, 2, 5, 0, 1]}),
    );
    assert_eq!(
        convert(&reg, &def, &dev, report),
        json!({"config_led_top_left_longpress": "ff4200000502050001"})
    );
}

/// Each action is published on its own; a release is a press and a release; an empty action
/// after a hold releases it.
#[test]
fn namron_4512793_actions() {
    let reg = registry();
    let (def, dev) = def_dev(&reg, "4512793", "Namron", "4512793");
    let send = |button: u8, action: u8| {
        let m = raw_msg("namronPrivateE004", &[0x19, 0x01, 0x00, button, action]);
        run(&reg, (&def, &dev), json!({}), &m)
    };
    let published = |actions: &[&str]| -> Vec<Action> {
        actions
            .iter()
            .map(|a| Action::PublishBefore(data(json!({ "action": a }))))
            .collect()
    };
    assert_eq!(send(3, 0), (json!({}), published(&["button_2_up_press"])));
    assert_eq!(
        send(6, 1),
        (
            json!({}),
            published(&["button_3_down_press", "button_3_down_release"])
        )
    );
    assert_eq!(send(1, 2), (json!({}), published(&["button_1_up_hold"])));
    assert_eq!(send(1, 9), (json!({}), published(&["button_1_up_release"])));
    // the hold is released only once
    assert_eq!(send(1, 9), (json!({}), vec![]));
}

/// Attribute 256 is the last action (source, action, user), 257 the last PIN code in ASCII or
/// BCD; the user of a PIN code request is published with the lock's answer.
#[test]
fn nimly_code_pro_actions_and_pin_codes() {
    let reg = registry();
    let (def, dev) = def_dev(&reg, "NimlyCodePRO", "Onesti Products AS", "NimlyCodePRO");
    let report = |data: Json| {
        convert(
            &reg,
            &def,
            &dev,
            msg("closuresDoorLock", "attributeReport", data),
        )
    };
    assert_eq!(
        report(json!({"256": 0x0202_0005})),
        json!({"last_unlock_user": "5", "last_unlock_source": "keypad", "action": "unlock",
               "action_user": 5, "action_source_name": "keypad"})
    );
    assert_eq!(
        report(json!({"256": 0x0501_0000})),
        json!({"last_lock_user": "0", "last_lock_source": "unattributed", "action": "lock",
               "action_user": 0, "action_source_name": "unattributed"})
    );
    let pin = |bytes: Json| report(json!({ "257": bytes }))["last_used_pin_code"].clone();
    assert_eq!(pin(json!([0x31, 0x32, 0x33, 0x34, 0])), json!("1234"));
    // two bytes are fewer than the minimum length (4): BCD
    assert_eq!(pin(json!([0x39, 0x39])), json!("3939"));
    assert_eq!(pin(json!([0x12, 0x34])), json!("1234"));
    assert_eq!(pin(json!([0xab, 0x01])), json!("ab01"));
    assert_eq!(pin(json!([0, 0])), json!(""));

    set_with(
        &reg,
        &def,
        &dev,
        json!({}),
        json!({"pin_code": {"user": 3, "user_type": "unrestricted", "user_enabled": true, "pin_code": 1234}}),
        "pin_code",
    )
    .unwrap();
    let answer = |status: u8| {
        let m = msg(
            "closuresDoorLock",
            "commandSetPinCodeRsp",
            json!({ "status": status }),
        );
        convert(&reg, &def, &dev, m)
    };
    assert_eq!(
        answer(0),
        json!({"action": "pin_code_added", "action_user": 3})
    );
    assert_eq!(
        answer(0),
        json!({"action": "pin_code_added"}),
        "the user was used"
    );
}

/// The meters of inputs 7..16: divisor and multiplier kept per endpoint; a divisor set writes,
/// reads the meter and reads the divisor back 250 ms later.
#[test]
fn ensystec_water_meters() {
    let reg = registry();
    let dev = with_endpoints(
        device("Ensystec.ELPC"),
        &[(1, &[6], &[]), (7, &[0x0702], &[])],
    );
    let def = def_of(&reg, &dev, "Ensystec-Leak-Protect-Zigbee");
    let meter = |data: Json| {
        convert(
            &reg,
            &def,
            &dev,
            ZclMessage {
                endpoint: 7,
                ..msg("seMetering", "readResponse", data)
            },
        )
    };
    assert_eq!(
        meter(json!({"currentSummDelivered": 1234})),
        json!({"input_1_water_meter_7": 1234})
    );
    assert_eq!(
        meter(json!({"divisor": 10, "multiplier": 3})),
        json!({"input_1_divisor_7": 10, "input_1_multiplier_7": 3})
    );
    assert_eq!(
        meter(json!({"currentSummDelivered": 1234})),
        json!({"input_1_water_meter_7": 370.2})
    );

    let (r, routed) = set_routed_with(
        &reg,
        &def,
        &dev,
        None,
        &Payload::new(),
        &data(json!({"input_1_divisor_7": 100})),
        "input_1_divisor_7",
    )
    .unwrap();
    assert_eq!(routed.endpoint, Some(7));
    assert_eq!(Json::Object(r.state), json!({"input_1_divisor": 100}));
    assert_eq!(r.actions.len(), 3);
    assert!(matches!(&r.actions[2], Action::Delayed { ms: 250, .. }));
    assert_eq!(
        meter(json!({"currentSummDelivered": 1234})),
        json!({"input_1_water_meter_7": 37.02})
    );
}
