//! Hand ports of herdsman's converters, checked against fixtures: what herdsman-converters
//! 26.139.0 publishes and sends for the messages and `/set`s of `fixtures/<name>.spec.json`
//! (`legacy_c2c`: the legacy Tuya converters; `inline_c4`: Tuya value converters written in a
//! definition; `thermostats`: the vendors' thermostats and sensors of batch D1; `bosch`;
//! `hue_ikea`: Philips Hue switches and sensors, IKEA remotes, motion sensor and air purifier).
//! Regenerate one with
//! `node .claude/skills/migrate-converter/scripts/js/converter-fixture.js
//! crates/devices/src/tests/fixtures/<name>.spec.json --out
//! crates/devices/src/tests/fixtures/<name>.json`.

use serde_json::{Map, Value as Json, json};

use super::*;
use crate::{CommandKey, CommandPayload, ZclCommand, ZclOptions};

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
        None if msg_type == "raw" => json!({"raw": m["frame"]}),
        None => m["data"].clone(),
    };
    ZclMessage {
        endpoint: m["endpoint"]
            .as_u64()
            .map_or(1, |e| u8::try_from(e).unwrap()),
        group_id: m["group_id"]
            .as_u64()
            .map_or(0, |g| u16::try_from(g).unwrap()),
        raw: serde_json::from_value(m["frame"].clone()).unwrap_or_default(),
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
pub(super) fn action_json(def: &Definition, a: &Action, with_seq: bool) -> Json {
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
            ) && !payload.is_empty()
            {
                out["dps"] = Json::Array(datapoints(&payload[2..]));
                if with_seq {
                    out["seq"] = json!(u16::from_le_bytes([payload[0], payload[1]]));
                }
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
        Action::Zcl(ZclAction::Command(c)) => {
            let mut out = json!({"command": c.cluster, "frame": wire_in(def.clusters(), c)});
            let mut options = Map::new();
            if let Some(code) = c.manufacturer_code {
                options.insert("manufacturerCode".into(), json!(code));
            }
            if c.disable_response {
                options.insert("disableResponse".into(), json!(true));
            }
            if c.disable_default_response {
                options.insert("disableDefaultResponse".into(), json!(true));
            }
            if !options.is_empty() {
                out["options"] = Json::Object(options);
            }
            out
        }
        Action::WithOptions { options, action } => with_options(
            action_json(def, &Action::Zcl((**action).clone()), with_seq),
            options,
        ),
        Action::Optional(action) => action_json(def, action, with_seq),
        Action::PublishState(payload) => json!({"publish": payload}),
        other => json!({"unexpected": format!("{other:?}")}),
    }
}

fn with_options(mut action: Json, options: &ZclOptions) -> Json {
    if let Some(policy) = options.send_policy {
        action["options"]["sendPolicy"] = json!(policy.as_str());
    }
    if options.default_response {
        action["options"]["disableDefaultResponse"] = json!(false);
    }
    action
}

/// What herdsman sent, as [`action_json`] gives it: a command's payload encoded, and the
/// options that don't change the frame (they are herdsman's default, or the definition's
/// `meta.disableDefaultResponse`, which the core adds) left out.
fn comparable_action(def: &Definition, action: &Json) -> Json {
    let mut action = action.clone();
    // attributes read by their ID
    if action.get("read").is_some() {
        for attribute in action["attributes"].as_array_mut().into_iter().flatten() {
            if attribute.is_number() {
                *attribute = json!(attribute.to_string());
            }
        }
    }
    let write = action.get("command").is_none();
    if let Some(Json::Object(options)) = action.get_mut("options") {
        if write || def.flags.disable_default_response {
            options.retain(|k, v| k != "disableDefaultResponse" || *v != json!(true));
        }
        options.retain(|k, v| k != "disableResponse" || *v != json!(false));
        if options.is_empty() {
            action.as_object_mut().unwrap().remove("options");
        }
    }
    let (Some(cluster), Some(payload)) = (action["command"].as_str(), action.get("payload")) else {
        return action;
    };
    let name = action["name"].as_str().expect("a command name");
    let command = ZclCommand::with(
        cluster,
        CommandKey::Name(name.into()),
        CommandPayload::Params(data(payload.clone())),
    );
    let mut out = json!({"command": cluster, "frame": wire_in(def.clusters(), &command)});
    if let Some(options) = action.get("options") {
        out["options"] = options.clone();
    }
    out
}

/// A result with its actions as [`comparable_action`].
fn comparable(def: &Definition, result: &Json) -> Json {
    let mut result = result.clone();
    let actions = result.get_mut("actions").and_then(Json::as_array_mut);
    for action in actions.into_iter().flatten() {
        *action = comparable_action(def, action);
    }
    result
}

/// Every number as JavaScript has it (`2050.0` is `2050`).
fn js_numbers(v: &Json) -> Json {
    match v {
        Json::Number(n) => n.as_f64().map_or(v.clone(), number_json),
        Json::Array(a) => a.iter().map(js_numbers).collect(),
        Json::Object(o) => o.iter().map(|(k, v)| (k.clone(), js_numbers(v))).collect(),
        _ => v.clone(),
    }
}

fn run_get(reg: &Registry, def: &Definition, dev: &DeviceRecord, g: &Json) -> Json {
    let key = g["key"].as_str().expect("key");
    let message = data(json!({ key: "" }));
    let state = data(g.get("state").cloned().unwrap_or_else(|| json!({})));
    let dev = &Arc::new(dev.test_copy());
    let meta = Meta::new(def, dev, reg.store(), &EMPTY, &state)
        .for_set(&message)
        .with_endpoint(g["endpoint_name"].as_str());
    match reg.convert_get(def, key, &meta) {
        Ok(actions) => {
            let actions: Vec<Json> = (actions.iter())
                .map(|a| action_json(def, a, false))
                .collect();
            json!({ "actions": actions })
        }
        Err(e) => json!({"error": format!("{e:#}")}),
    }
}

/// Whether `got` is what herdsman gave (a script's error keeps Rhai's wrapper around herdsman's
/// message).
fn same(def: &Definition, got: &Json, expected: &Json) -> bool {
    match (got["error"].as_str(), expected["error"].as_str()) {
        (Some(got), Some(expected)) => got.contains(expected),
        _ => js_numbers(&comparable(def, got)) == js_numbers(&comparable(def, expected)),
    }
}

fn run_set(reg: &Registry, def: &Definition, dev: &DeviceRecord, s: &Json) -> Json {
    let key = s["key"].as_str().expect("key");
    let value = s["value"].clone();
    let state = data(s.get("state").cloned().unwrap_or_else(|| json!({})));
    let options = data(s.get("options").cloned().unwrap_or_else(|| json!({})));
    let message = match s.get("message") {
        Some(message) => data(message.clone()),
        None => data(json!({ key: value.clone() })),
    };
    let dev = &Arc::new(device_of(dev, s));
    let meta = Meta::new(def, dev, reg.store(), &options, &state)
        .for_set(&message)
        .with_endpoint(s["endpoint_name"].as_str());
    let Some(index) = reg.find_converter_on(def, key, s["endpoint_name"].as_str()) else {
        return json!({"error": format!("no converter for '{key}'")});
    };
    match reg.run_set(def, index, key, &value, &meta) {
        Ok(r) => {
            let with_seq = s["seq"] == json!(true);
            let actions: Vec<Json> = (r.actions.iter())
                // pauses, timers and what is sent later aren't in the fixture
                .filter(|a| {
                    !matches!(
                        a,
                        Action::Wait { .. }
                            | Action::Timer { .. }
                            | Action::CancelTimers { .. }
                            | Action::Delayed { .. }
                    )
                })
                .map(|a| action_json(def, a, with_seq))
                .collect();
            json!({"state": Json::Object(r.state), "actions": actions})
        }
        Err(e) => json!({"error": format!("{e:#}")}),
    }
}

/// The device with the `device_meta` of the message or set (herdsman's `device.meta`).
fn device_of(dev: &DeviceRecord, m: &Json) -> DeviceRecord {
    let mut dev = dev.test_copy();
    if let Some(Json::Object(meta)) = m.get("device_meta") {
        dev.meta.extend(meta.clone());
    }
    dev
}

/// What the message publishes: the converters' payload over the responders' `publish_before`.
fn received(reg: &Registry, def: &Definition, msg: &ZclMessage, meta: &Meta) -> Payload {
    let payload = reg.convert_from_zigbee(def, msg, meta);
    let mut all = Payload::new();
    for a in reg.respond(def, msg, meta) {
        if let Action::PublishBefore(p) = a {
            all.extend(p);
        }
    }
    all.extend(payload);
    all
}

#[test]
fn legacy_converters_match_herdsman() {
    replay(include_str!("fixtures/legacy_c2c.json"));
}

#[test]
fn inline_value_converters_match_herdsman() {
    replay(include_str!("fixtures/inline_c4.json"));
}

/// Every message and set of the fixture gives what herdsman gave.
fn replay(fixture: &str) {
    let reg = registry();
    let fixture: Vec<Json> = serde_json::from_str(fixture).expect("fixture");
    let mut failures = vec![];
    for device in &fixture {
        let model = device["model"].as_str().unwrap();
        let mut dev = DeviceRecord {
            date_code: device["date_code"].as_str().map(Into::into),
            ..tuya_device(
                device["model_id"].as_str().unwrap(),
                device["manufacturer"].as_str().unwrap_or_default(),
            )
        };
        // herdsman's side answers `supportsInputCluster` with true for every cluster
        for cluster in device["input_clusters"].as_array().into_iter().flatten() {
            let cluster = u16::try_from(cluster.as_u64().unwrap()).unwrap();
            dev.ep_list = vec![1];
            dev.endpoint_mut(1).in_cluster_list.push(cluster);
        }
        let def = reg.find_device(&dev).expect(model);
        assert_eq!(def.model, model);
        for m in device["messages"].as_array().into_iter().flatten() {
            let state = data(m.get("state").cloned().unwrap_or_else(|| json!({})));
            let options = data(m.get("options").cloned().unwrap_or_else(|| json!({})));
            let dev = Arc::new(device_of(&dev, m));
            let meta = Meta::new(&def, &dev, reg.store(), &options, &state);
            let got = Json::Object(received(&reg, &def, &message_of(m), &meta));
            if js_numbers(&got) != js_numbers(&m["expected"]) {
                failures.push(format!("{model} {m}\n  got {got}"));
            }
        }
        for s in device["sets"].as_array().into_iter().flatten() {
            let got = run_set(&reg, &def, &dev, s);
            if !same(&def, &got, &s["expected"]) {
                failures.push(format!("{model} {s}\n  got {got}"));
            }
        }
        for g in device["gets"].as_array().into_iter().flatten() {
            let got = run_get(&reg, &def, &dev, g);
            if !same(&def, &got, &g["expected"]) {
                failures.push(format!("{model} get {g}\n  got {got}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn thermostats_match_herdsman() {
    replay(include_str!("fixtures/thermostats.json"));
}

#[test]
fn bosch_matches_herdsman() {
    replay(include_str!("fixtures/bosch.json"));
}

#[test]
fn hue_and_ikea_match_herdsman() {
    replay(include_str!("fixtures/hue_ikea.json"));
}
