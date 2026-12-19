//! Tuya devices.

mod base;
mod breakers;
mod buttons;
mod converters;
mod covers;
mod dp_extends;
mod herdsman_fixtures;
mod inline_ports;
mod legacy;
mod legacy_lights;
mod legacy_thermostat_families;
mod legacy_thermostats;
mod lights;
mod local;
mod local_batch;
mod matching;
mod meters;
mod ported_functions;
mod rcbo;
mod schedule_values;
mod script_ports;
mod script_values;
mod sensors;
mod sygonix;
mod thermostat_values;

use serde_json::{Value as Json, json};

use super::*;

/// A `commandDataReport` of the datapoints `dps`.
fn report(dps: Json) -> ZclMessage {
    msg(
        "manuSpecificTuya",
        "commandDataReport",
        json!({"seq": 1, "dpValues": dps}),
    )
}

/// A value (type 2) datapoint.
pub(super) fn value_dp(dp: u8, value: u32) -> Json {
    json!({"dp": dp, "datatype": 2, "data": value.to_be_bytes()})
}

/// A bool (type 1) datapoint.
fn bool_dp(dp: u8, value: bool) -> Json {
    json!({"dp": dp, "datatype": 1, "data": [u8::from(value)]})
}

/// An enum (type 4) datapoint.
fn enum_dp(dp: u8, value: u8) -> Json {
    json!({"dp": dp, "datatype": 4, "data": [value]})
}

/// A raw (type 0) datapoint.
fn raw_dp(dp: u8, bytes: &[u8]) -> Json {
    json!({"dp": dp, "datatype": 0, "data": bytes})
}

/// A string (type 3) datapoint.
fn string_dp(dp: u8, text: &str) -> Json {
    json!({"dp": dp, "datatype": 3, "data": text.as_bytes()})
}

/// The definition of a Tuya device and the device.
fn tuya(reg: &Registry, model_id: &str, manufacturer: &str) -> (Arc<Definition>, DeviceRecord) {
    let dev = tuya_device(model_id, manufacturer);
    let def = reg.find_device(&dev).expect(manufacturer);
    (def, dev)
}

/// `convertSet` of `key` with the device's cached `state`.
fn set_with_state(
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

/// `convertSet` of `key` in an empty state.
fn set(
    reg: &Registry,
    def: (&Definition, &DeviceRecord),
    key: &str,
    value: Json,
) -> anyhow::Result<SetResult> {
    set_with_state(reg, def, key, value, json!({}))
}

/// The sequence number (uint16, little endian) and the datapoints of the only command.
fn request(r: &SetResult) -> (Vec<u8>, Vec<u8>) {
    let [action] = r.actions.as_slice() else {
        panic!("one command: {:?}", r.actions)
    };
    let (cluster, id, payload) = command_of(action);
    assert_eq!((cluster, id), ("manuSpecificTuya", 0x00));
    (payload[..2].to_vec(), payload[2..].to_vec())
}

/// The datapoint frame after the sequence number: `[dp, type, len_hi, len_lo, data..]`.
fn frames(actions: &[Action]) -> Vec<Vec<u8>> {
    actions
        .iter()
        .map(|a| {
            let (cluster, id, payload) = command_of(a);
            assert_eq!((cluster, id), ("manuSpecificTuya", 0x00));
            payload[2..].to_vec()
        })
        .collect()
}

fn tuya_meta<'a>(
    reg: &'a Registry,
    def: &'a Definition,
    dev: &'a Arc<DeviceRecord>,
    message: &'a Payload,
    endpoint: Option<&'a str>,
) -> SetMeta<'a> {
    Meta::new(def, dev, reg.store(), message, message)
        .for_set(message)
        .with_endpoint(endpoint)
}

/// The datapoints of each command, and the pauses between them.
fn steps(r: &SetResult) -> Vec<Json> {
    r.actions
        .iter()
        .map(|a| match a {
            Action::Wait { ms } => json!({ "wait": ms }),
            a => {
                let (cluster, _, payload) = command_of(a);
                assert_eq!(cluster, "manuSpecificTuya");
                json!(payload[2..])
            }
        })
        .collect()
}
