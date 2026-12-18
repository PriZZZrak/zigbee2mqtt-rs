//! `override_ha_discovery_payload` (herdsman `meta.overrideHaDiscoveryPayload`): the
//! definition's hook changes a device's Home Assistant discovery payloads. Expected values are
//! what herdsman-converters 26.139.0's functions (asteroid.ts) make of the same payloads.

use serde_json::{Value as Json, json};

use super::*;

/// The payload as the hook changes it.
fn hook(reg: &Registry, def: &Definition, payload: Json) -> Json {
    let mut p = data(payload);
    reg.override_ha_discovery(def, &mut p, &EMPTY).unwrap();
    Json::Object(p)
}

const STATUS_TEMPLATE: &str =
    "{{ 'online' if value_json.sensor_status | default('ERROR') == 'OK' else 'offline' }}";

#[test]
fn asteroid_names_the_probe_and_makes_measurements_depend_on_it() {
    let reg = registry();
    let dev = device("Sensor Unit TP1 Z");
    let def = def_of(&reg, &dev, "Sensor Unit TP1 Z");
    let tp1 = |p: Json| hook(&reg, &def, p);
    let bridge = json!({"topic": "zigbee2mqtt/bridge/state"});

    assert_eq!(
        tp1(json!({"name": "Sensor status", "value_template": "{{ value_json.sensor_status }}"})),
        json!({"name": "XDB401", "value_template": "{{ value_json.sensor_status }}"})
    );
    // `\bdisplay_1\b` in the template, `(?:^|_)reset_pairing_2$` in the object id, a name in
    // any case
    assert_eq!(
        tp1(json!({"name": "Display 1", "value_template": "{{ value_json.display_1 }}"}))["name"],
        "Display"
    );
    assert_eq!(
        tp1(json!({"name": "x", "object_id": "garden_reset_pairing_2"}))["name"],
        "Reset pairing"
    );
    assert_eq!(
        tp1(json!({"name": "RESET PAIRING 2"}))["name"],
        "Reset pairing"
    );
    // not on a word boundary or at the end
    assert_eq!(
        tp1(
            json!({"name": "x", "value_template": "{{ value_json.display_10 }}", "object_id": "reset_pairing_20"})
        ),
        json!({"name": "x", "value_template": "{{ value_json.display_10 }}", "object_id": "reset_pairing_20"})
    );

    // a measurement: also available only while the probe reports "OK"
    let pressure = json!({"device_class": "pressure", "state_topic": "zigbee2mqtt/tank",
                          "availability": [bridge], "availability_mode": "all"});
    assert_eq!(
        tp1(pressure),
        json!({"device_class": "pressure", "state_topic": "zigbee2mqtt/tank",
               "availability": [bridge, {"topic": "zigbee2mqtt/tank", "value_template": STATUS_TEMPLATE,
                                         "payload_available": "online", "payload_not_available": "offline"}],
               "availability_mode": "all"})
    );
    // without availability (`homeassistant` options removed it), the probe's alone
    assert_eq!(
        tp1(json!({"device_class": "temperature", "state_topic": "t"}))["availability"],
        json!([{"topic": "t", "value_template": STATUS_TEMPLATE,
                "payload_available": "online", "payload_not_available": "offline"}])
    );
    // other classes, and a measurement without a state topic, stay as they are
    let humidity = json!({"device_class": "humidity", "state_topic": "t"});
    assert_eq!(tp1(humidity.clone()), humidity);
    let no_topic = json!({"device_class": "temperature"});
    assert_eq!(tp1(no_topic.clone()), no_topic);

    // T1 Z: only the temperature depends on the probe, which is a DS18B20
    let dev = device("Sensor Unit T1 Z");
    let t1 = def_of(&reg, &dev, "Sensor Unit T1 Z");
    let p = hook(
        &reg,
        &t1,
        json!({"value_template": "{{ value_json.sensor_status }}"}),
    );
    assert_eq!(p["name"], "DS18B20");
    let pressure = json!({"device_class": "pressure", "state_topic": "t"});
    assert_eq!(hook(&reg, &t1, pressure.clone()), pressure);
}

#[test]
fn a_hook_must_return_the_payload() {
    let script = r#"
        device(#{ zigbee_model: ["MINE1"], model: "MINE1", vendor: "Me", description: "Test",
                  override_ha_discovery_payload: |payload, options| { payload.name = "x"; },
                  extend: [on_off()] });
        device(#{ zigbee_model: ["MINE2"], model: "MINE2", vendor: "Me", description: "Test",
                  extend: [on_off()] });
    "#;
    let dir = scripts_dir("ha-discovery-hook", &[("me/mine.rhai", script)]);
    let reg = Registry::load_dirs(&[(Location::Dir(&dir), Source::External)]).unwrap();
    let def = reg.find(Some("MINE1"), None).unwrap();
    let mut p = data(json!({"name": "a"}));
    let err = reg.override_ha_discovery(&def, &mut p, &EMPTY).unwrap_err();
    assert!(err.to_string().contains("must return the payload"), "{err}");
    assert_eq!(p, data(json!({"name": "a"})), "unchanged");
    // a definition without a hook leaves the payload alone
    let plain = reg.find(Some("MINE2"), None).unwrap();
    reg.override_ha_discovery(&plain, &mut p, &EMPTY).unwrap();
    assert_eq!(p, data(json!({"name": "a"})));
    let _ = std::fs::remove_dir_all(dir);
}
