//! Zosung IR blasters: what the scripts add to `vendors/zosung` (whose own tests check the
//! messages; the transfer is tested against the core in `crates/zigbee`).

use serde_json::json;

use super::stateful_buttons::{def_dev, run};
use super::tuya::value_dp;
use super::*;

/// herdsman-converters' errors of `zgIr01TimingsToBroadlinkBase64`, only for `ir_emitter`.
#[test]
fn zg_ir01_rejects_invalid_timings() {
    let reg = registry();
    let (def, dev) = def_dev(&reg, "ZG-IR01", "HOBEIAN", "ZG-IR01");
    let set = |key: &str, timings: Json| {
        let message = json!({ key: {"timings": timings} });
        set_with(&reg, &def, &dev, json!({}), message, key)
            .map(drop)
            .map_err(|e| e.to_string())
    };
    for (timings, error) in [
        (json!([]), "IR timings must be a non-empty array"),
        (json!([0]), "Invalid IR timing: 0"),
        (json!(["x"]), "Invalid IR timing: x"),
        (json!([3_000_000]), "IR timing too long: 3000000"),
    ] {
        let e = set("ir_emitter", timings).unwrap_err();
        assert!(e.contains(error), "{e}");
    }
    assert_eq!(set("ir_emitter", json!([9000, -4500])), Ok(()));
    assert_eq!(set("ir_code_to_send", json!([100])), Ok(()));
}

/// The temperature comes in the unit the device shows.
#[test]
fn zg_ir01_temperature_is_converted_to_celsius() {
    let reg = registry();
    let (def, dev) = def_dev(&reg, "ZG-IR01", "HOBEIAN", "ZG-IR01");
    let report = |state: Json| {
        let m = msg(
            "manuSpecificTuya",
            "commandDataReport",
            json!({"seq": 1, "dpValues": [value_dp(109, 725)]}),
        );
        convert_in(&reg, &def, &dev, state, m)["temperature"].clone()
    };
    assert_eq!(report(json!({})), json!(72.5));
    assert_eq!(report(json!({"temperature_unit": "celsius"})), json!(72.5));
    assert_eq!(
        report(json!({"temperature_unit": "fahrenheit"})),
        json!(22.5)
    );
}

/// A command without a transfer is answered only with sequence number 0, as in herdsman.
#[test]
fn messages_without_a_transfer() {
    let reg = registry();
    let (def, dev) = def_dev(&reg, "TS1201", "_TZ3290_u9xac5rv", "ZS05");
    let actions = |command: &str, seq: u16| {
        let data = json!({"zero": 0, "seq": seq, "position": 0, "maxlen": 56, "msgpart": [1], "msgpartcrc": 1});
        let m = msg("zosungIRTransmit", command, data);
        let (state, actions) = run(&reg, (&def, &dev), json!({}), &m);
        assert_eq!(state, json!({}));
        actions.len()
    };
    for command in [
        "commandZosungSendIRCode01",
        "commandZosungSendIRCode02",
        "commandZosungSendIRCode03Resp",
        "commandZosungSendIRCode05Resp",
    ] {
        assert_eq!((actions(command, 0), actions(command, 1)), (0, 0));
    }
    assert_eq!(actions("commandZosungSendIRCode04", 0), 1);
}
