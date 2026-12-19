//! The hand ports of herdsman's legacy Tuya converters (batch C2c), checked against
//! `fixtures/legacy_c2c.json`: what herdsman-converters 26.139.0 publishes and sends for the
//! messages and `/set`s of `fixtures/legacy_c2c.spec.json`. Regenerate it with
//! `node .claude/skills/migrate-converter/scripts/js/converter-fixture.js
//! crates/devices/src/tests/tuya/fixtures/legacy_c2c.spec.json --out
//! crates/devices/src/tests/tuya/fixtures/legacy_c2c.json`.

use serde_json::{Map, Value as Json, json};

use super::*;
use crate::CommandPayload;

const FIXTURE: &str = include_str!("fixtures/legacy_c2c.json");

/// A message of the fixture: a manuSpecificTuya report of `dps`, or `data` of a cluster.
fn message_of(m: &Json) -> ZclMessage {
    let cluster = m["cluster"].as_str().unwrap_or("manuSpecificTuya");
    let msg_type = m["type"].as_str().unwrap_or("commandDataReport");
    let data = match m["dps"].as_array() {
        Some(dps) => {
            let dps: Vec<Json> = (dps.iter())
                .map(|d| json!({"dp": d[0], "datatype": d[1], "data": d[2]}))
                .collect();
            json!({"seq": 1, "dpValues": dps})
        }
        None => m["data"].clone(),
    };
    ZclMessage {
        endpoint: m["endpoint"]
            .as_u64()
            .map_or(1, |e| u8::try_from(e).unwrap()),
        ..msg(cluster, msg_type, data)
    }
}

/// `[dp, datatype, [bytes]]` of each datapoint after the sequence number.
fn datapoints(mut frame: &[u8]) -> Vec<Json> {
    let mut dps = vec![];
    while frame.len() >= 4 {
        let len = usize::from(u16::from_be_bytes([frame[2], frame[3]]));
        dps.push(json!([frame[0], frame[1], frame[4..4 + len]]));
        frame = &frame[4 + len..];
    }
    dps
}

/// An action as the fixture writes what herdsman sent.
fn action_json(def: &Definition, a: &Action) -> Json {
    match a {
        Action::Zcl(ZclAction::Command(c)) if c.cluster == "manuSpecificTuya" => {
            let (_, id, payload) = command_in(def, a);
            let name = match id {
                0x00 => "dataRequest",
                0x03 => "dataQuery",
                0x04 => "sendData",
                other => panic!("Tuya command {other}"),
            };
            let mut out = json!({"command": c.cluster, "name": name});
            if matches!(
                c.payload,
                CommandPayload::Bytes(_) | CommandPayload::Params(_)
            ) {
                out["dps"] = Json::Array(datapoints(&payload[2..]));
            }
            if c.disable_default_response {
                out["options"] = json!({"disableDefaultResponse": true});
            }
            out
        }
        Action::Zcl(ZclAction::Write {
            cluster,
            attributes,
            manufacturer_code,
            ..
        }) => {
            let mut values = Map::new();
            for (name, data_type, value) in attributes {
                let v = match data_type {
                    Some(t) if name.parse::<u16>().is_ok() => json!({"value": value, "type": t}),
                    _ => value.clone(),
                };
                values.insert(name.clone(), v);
            }
            let mut out = json!({"write": cluster, "attributes": values});
            if let Some(code) = manufacturer_code {
                out["options"] = json!({"manufacturerCode": code});
            }
            out
        }
        Action::Zcl(ZclAction::Read {
            cluster,
            attributes,
            manufacturer_code,
            ..
        }) => {
            let mut out = json!({"read": cluster, "attributes": attributes});
            if let Some(code) = manufacturer_code {
                out["options"] = json!({"manufacturerCode": code});
            }
            out
        }
        other => json!({"unexpected": format!("{other:?}")}),
    }
}

fn run_set(reg: &Registry, def: &Definition, dev: &DeviceRecord, s: &Json) -> Json {
    let key = s["key"].as_str().expect("key");
    let value = s["value"].clone();
    let state = data(s.get("state").cloned().unwrap_or_else(|| json!({})));
    let options = data(s.get("options").cloned().unwrap_or_else(|| json!({})));
    let message = data(json!({ key: value.clone() }));
    let dev = &Arc::new(dev.test_copy());
    let meta = Meta::new(def, dev, reg.store(), &options, &state)
        .for_set(&message)
        .with_endpoint(s["endpoint_name"].as_str());
    let Some(index) = reg.find_converter(def, key) else {
        return json!({"error": format!("no converter for '{key}'")});
    };
    match reg.run_set(def, index, key, &value, &meta) {
        Ok(r) => {
            let actions: Vec<Json> = r.actions.iter().map(|a| action_json(def, a)).collect();
            json!({"state": Json::Object(r.state), "actions": actions})
        }
        Err(e) => json!({"error": format!("{e:#}")}),
    }
}

/// Every message and set of the fixture gives what herdsman gave.
#[test]
fn legacy_converters_match_herdsman() {
    let reg = registry();
    let fixture: Vec<Json> = serde_json::from_str(FIXTURE).expect("fixture");
    let mut failures = vec![];
    for device in &fixture {
        let model = device["model"].as_str().unwrap();
        let dev = tuya_device(
            device["model_id"].as_str().unwrap(),
            device["manufacturer"].as_str().unwrap_or_default(),
        );
        let def = reg.find_device(&dev).expect(model);
        assert_eq!(def.model, model);
        for m in device["messages"].as_array().into_iter().flatten() {
            let state = data(m.get("state").cloned().unwrap_or_else(|| json!({})));
            let options = data(m.get("options").cloned().unwrap_or_else(|| json!({})));
            let dev = Arc::new(dev.test_copy());
            let meta = Meta::new(&def, &dev, reg.store(), &options, &state);
            let got = Json::Object(reg.convert_from_zigbee(&def, &message_of(m), &meta));
            if got != m["expected"] {
                failures.push(format!("{model} {m}\n  got {got}"));
            }
        }
        for s in device["sets"].as_array().into_iter().flatten() {
            let got = run_set(&reg, &def, &dev, s);
            let expected = &s["expected"];
            // a script's error keeps Rhai's wrapper around herdsman's message
            let same = match (got["error"].as_str(), expected["error"].as_str()) {
                (Some(got), Some(expected)) => got.contains(expected),
                _ => got == *expected,
            };
            if !same {
                failures.push(format!("{model} {s}\n  got {got}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
