//! Tuya energy meters whose scripts keep state between messages: PJ-1203A (channel values
//! cached until a channel is complete) and Moes ZM6LT1 / ZM7LT3 (datapoint reports reassembled
//! from Zosung segments). Expected values follow herdsman-converters 26.139.0.

use super::super::stateful_buttons::{def_dev, run};
use super::*;

/// A report with this Tuya sequence number.
fn report_seq(seq: u32, dps: Json) -> ZclMessage {
    msg(
        "manuSpecificTuya",
        "commandDataReport",
        json!({"seq": seq, "dpValues": dps}),
    )
}

/// Channel A, then B: published once the power factor completes a channel; `power_ab` adds
/// the signed powers (B produces).
#[test]
fn pj_1203a_publishes_complete_channels() {
    let reg = registry();
    let (def, dev) = def_dev(&reg, "TS0601", "_TZE204_81yrt3lo", "PJ-1203A");
    let report = |seq: u32, dps: Json| convert(&reg, &def, &dev, report_seq(seq, dps));
    assert_eq!(
        report(
            256,
            json!([value_dp(101, 805), value_dp(113, 400), enum_dp(102, 0)])
        ),
        json!({})
    );
    let a = report(512, json!([value_dp(110, 95)]));
    assert!(a["timestamp_a"].as_str().unwrap().ends_with('Z'));
    let mut a = a.as_object().unwrap().clone();
    a.remove("timestamp_a");
    assert_eq!(
        Json::Object(a),
        json!({"power_a": 80.5, "current_a": 0.4, "power_factor_a": 95, "energy_flow_a": "consuming"})
    );
    report(
        768,
        json!([value_dp(105, 371), value_dp(114, 200), enum_dp(104, 1)]),
    );
    let b = report(1024, json!([value_dp(121, 90)]));
    assert_eq!(
        (&b["power_b"], &b["energy_flow_b"], &b["power_ab"]),
        (&json!(37.1), &json!("producing"), &json!(43.4)),
        "79.8 - 37.1 style rounding: 10 * 80.5 - 10 * 37.1, rounded, / 10"
    );
    // a gap in the sequence numbers drops the cached values
    report(1280, json!([value_dp(101, 805), value_dp(113, 400)]));
    report(4096, json!([enum_dp(102, 0)]));
    assert_eq!(report(4352, json!([value_dp(110, 95)])), json!({}));
}

/// Zero power is a channel without flow, published at once; energies by direction.
#[test]
fn pj_1203a_zero_power_and_energy() {
    let reg = registry();
    let (def, dev) = def_dev(&reg, "TS0601", "_TZE204_81yrt3lo", "PJ-1203A");
    let zero = convert(&reg, &def, &dev, report_seq(256, json!([value_dp(101, 0)])));
    assert_eq!(
        (
            &zero["power_a"],
            &zero["current_a"],
            &zero["power_factor_a"]
        ),
        (&json!(0), &json!(0), &json!(100))
    );
    let energy = |options: Json| {
        let m = report_seq(512, json!([value_dp(106, 12345), value_dp(107, 50)]));
        run(&reg, (&def, &dev), options, &m).0
    };
    assert_eq!(
        energy(json!({})),
        json!({"energy_a": 123.45, "energy_produced_a": 0.5})
    );
    assert_eq!(
        energy(json!({"invert_energy_flow_a": true})),
        json!({"energy_produced_a": 123.45, "energy_a": 0.5})
    );
}

/// The command name and parameters of a Zosung command to endpoint 1.
fn zosung(a: &Action) -> (&str, Json) {
    match a {
        Action::Zcl(ZclAction::Command(ZclCommand {
            cluster,
            command: CommandKey::Name(name),
            payload: CommandPayload::Params(params),
            endpoint: Some(1),
            disable_default_response: true,
            ..
        })) if cluster == "zosungIRTransmit" => (name.as_str(), Json::Object(params.clone())),
        other => panic!("not a Zosung command: {other:?}"),
    }
}

/// A segmented report: the start asks for the first fragment, each fragment for the next, the
/// last one is acknowledged and its packed datapoints decoded with the definition's table.
#[test]
fn zm7lt3_reassembles_segmented_reports() {
    let reg = registry();
    let (def, dev) = def_dev(&reg, "TS0601", "_TZE284_cf4b5ktf", "ZM7LT3");
    let phase = [
        0x02, 0x0f, 0x09, 0x10, 0x00, 0x13, 0x88, 0x00, 0x04, 0xb0, 0x00, 0x00, 0x64, 0x00, 0x04,
        0xe2, 96, 0x01,
    ];
    let mut payload = vec![0x07, 0x00, 9, 2, 0, 4, 0, 0, 0x05, 0xdc, 6, 0, 0, 18];
    payload.extend_from_slice(&phase);
    let start = msg(
        "zosungIRTransmit",
        "commandZosungSendIRCode00",
        json!({"seq": 5, "length": payload.len(), "unk1": 0, "unk2": 0xef00, "unk3": 0, "cmd": 2, "unk4": 0}),
    );
    let (state, actions) = run(&reg, (&def, &dev), json!({}), &start);
    assert_eq!(state, json!({}));
    let names: Vec<_> = actions.iter().map(zosung).collect();
    assert_eq!(
        names,
        [
            (
                "zosungSendIRCode01",
                json!({"zero": 0, "seq": 5, "length": 32, "unk1": 0, "unk2": 0xef00, "unk3": 0, "cmd": 2, "unk4": 0})
            ),
            (
                "zosungSendIRCode02",
                json!({"seq": 5, "position": 0, "maxlen": 0x38})
            ),
        ]
    );
    let fragment = |position: usize, part: &[u8]| {
        let crc = part.iter().fold(0u8, |s, b| s.wrapping_add(*b));
        let m = msg(
            "zosungIRTransmit",
            "commandZosungSendIRCode03Resp",
            json!({"zero": 0, "seq": 5, "position": position, "msgpart": part, "msgpartcrc": crc}),
        );
        run(&reg, (&def, &dev), json!({}), &m)
    };
    let (state, actions) = fragment(0, &payload[..20]);
    assert_eq!(state, json!({}));
    assert_eq!(
        actions.iter().map(zosung).collect::<Vec<_>>(),
        [(
            "zosungSendIRCode02",
            json!({"seq": 5, "position": 20, "maxlen": 0x38})
        )]
    );
    // a repeated fragment is ignored
    assert_eq!(fragment(0, &payload[..20]), (json!({}), vec![]));
    let (state, actions) = fragment(20, &payload[20..]);
    assert_eq!(
        state,
        json!({"power": 1500, "voltage_l1": 232, "current_l1": -5, "power_l1": 1200,
               "power_reactive_l1": 100, "power_apparent_l1": 1250, "power_factor_l1": 0.96})
    );
    assert_eq!(
        actions.iter().map(zosung).collect::<Vec<_>>(),
        [(
            "zosungSendIRCode04",
            json!({"zero0": 0, "seq": 5, "zero1": 0})
        )]
    );
    // the transfer is done: another fragment of it is ignored
    assert_eq!(fragment(32, &[1]), (json!({}), vec![]));
}

/// DP 17 records the thresholds; a new threshold rewrites its record of the last report.
#[test]
fn zm7lt3_alarm_thresholds() {
    let reg = registry();
    let (def, dev) = def_dev(&reg, "TS0601", "_TZE284_cf4b5ktf", "ZM7LT3");
    let records = [1, 1, 0, 63, 3, 1, 1, 9, 4, 1, 0, 190];
    let state = convert(&reg, &def, &dev, report(json!([raw_dp(17, &records)])));
    assert_eq!(
        state,
        json!({"alarm_settings_raw": "0101003F03010109040100BE", "over_current_threshold": 63,
               "over_voltage_threshold": 265, "under_voltage_threshold": 190})
    );
    let set = |state: Json, value: Json| {
        set_with(
            &reg,
            &def,
            &dev,
            state,
            json!({"over_voltage_threshold": value}),
            "over_voltage_threshold",
        )
    };
    let r = set(
        json!({"alarm_settings_raw": "0101003F03010109040100BE"}),
        json!(250),
    )
    .unwrap();
    assert!(r.state.is_empty(), "optimistic: false");
    assert_eq!(r.actions.len(), 1);
    assert!(
        set(
            json!({"alarm_settings_raw": "0101003F03010109040100BE"}),
            json!(301)
        )
        .unwrap_err()
        .to_string()
        .contains("over_voltage_threshold must be an integer between 230 and 300")
    );
    assert!(
        set(json!({}), json!(250))
            .unwrap_err()
            .to_string()
            .contains("Wait for a valid DP17 report before changing alarm thresholds")
    );
    let status = convert(&reg, &def, &dev, report(json!([value_dp(10, 0x15)])));
    assert_eq!(
        status,
        json!({"alarm_status": "over_current_alarm, over_voltage_alarm, unknown_fault_bits_0x10"})
    );
}
