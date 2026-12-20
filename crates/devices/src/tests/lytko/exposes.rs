use serde_json::{Value as Json, json};

use super::*;

const FAULT_NAMES: [&str; 9] = [
    "fault_reason",
    "fault_mask",
    "fault_heating_while_off",
    "fault_heater_open",
    "fault_overcurrent",
    "fault_element_degraded",
    "fault_sensor",
    "fault_current_invalid",
    "fault_overload_trip",
];

fn properties(exposes: &Json) -> Vec<String> {
    exposes
        .as_array()
        .expect("exposes")
        .iter()
        .map(|e| {
            e["property"]
                .as_str()
                .or_else(|| e["type"].as_str())
                .expect("property or type")
                .to_string()
        })
        .collect()
}

fn suffix(names: &[&str], n: Option<&str>) -> Vec<String> {
    names
        .iter()
        .map(|name| match n {
            Some(n) => format!("{name}_{n}"),
            None => (*name).to_string(),
        })
        .collect()
}

fn meter(n: Option<&str>) -> Vec<String> {
    suffix(&["current", "power", "energy"], n)
}

fn faults(n: Option<&str>) -> Vec<String> {
    suffix(&FAULT_NAMES, n)
}

fn thermo(n: Option<&str>) -> Vec<String> {
    let mut out = vec!["climate".to_string()];
    out.extend(suffix(&["sensor_type", "hysteresis", "correction"], n));
    out
}

fn switch(n: Option<&str>) -> Vec<String> {
    let mut out = vec!["switch".to_string()];
    out.extend(suffix(&["switch_type", "decoupled", "contact"], n));
    out
}

fn single_props() -> Vec<String> {
    let mut out = thermo(None);
    out.extend(meter(None));
    out.extend(faults(None));
    out.extend(suffix(&["action", "contact", "recovery"], None));
    out
}

fn single_switch_props() -> Vec<String> {
    let mut out = suffix(&["contact_button"], None);
    out.extend(switch(Some("l1")));
    out.extend(meter(Some("l1")));
    out.extend(faults(Some("l1")));
    out.extend(suffix(&["action", "recovery"], None));
    out
}

fn tt_props() -> Vec<String> {
    let mut out = thermo(Some("l1"));
    out.extend(meter(Some("l1")));
    out.extend(faults(Some("l1")));
    out.extend(thermo(Some("l2")));
    out.extend(meter(Some("l2")));
    out.extend(faults(Some("l2")));
    out.push("recovery".into());
    out
}

fn ts_props() -> Vec<String> {
    let mut out = thermo(Some("l1"));
    out.extend(meter(Some("l1")));
    out.extend(faults(Some("l1")));
    out.extend(switch(Some("l2")));
    out.extend(meter(Some("l2")));
    out.extend(faults(Some("l2")));
    out.extend(suffix(&["action", "recovery"], None));
    out
}

fn ss_props() -> Vec<String> {
    let mut out = switch(Some("l1"));
    out.extend(meter(Some("l1")));
    out.extend(faults(Some("l1")));
    out.extend(switch(Some("l2")));
    out.extend(meter(Some("l2")));
    out.extend(faults(Some("l2")));
    out.extend(suffix(&["action", "recovery"], None));
    out
}

#[test]
fn exposes_match_the_external_converter() {
    let reg = registry();
    let expected = [
        ("L101Ze.v2", single_props()),
        ("L100Ze.v2", single_props()),
        ("L101Ze.v2-S", single_switch_props()),
        ("L101Ze.v2-TT", tt_props()),
        ("L101Ze.v2-TS", ts_props()),
        ("L101Ze.v2-SS", ss_props()),
    ];
    for (model, want) in expected {
        let dev = device(model);
        let def = def_of(&reg, &dev, model);
        let exposes = serde_json::to_value(def.exposes_for(Some(&dev))).unwrap();
        assert_eq!(properties(&exposes), want, "{model}");
    }
}

#[test]
fn single_thermostat_exposes() {
    let reg = registry();
    let dev = device("L101Ze.v2");
    let def = def_of(&reg, &dev, "L101Ze.v2");
    let exposes = serde_json::to_value(def.exposes_for(Some(&dev))).unwrap();
    assert_eq!(
        exposes[2]["description"],
        "How far the temperature must deviate before the relay switches. Less is more precise, but the relay clicks more often."
    );
    assert_eq!(exposes[2]["value_min"], 0.5);
    assert_eq!(exposes[2]["value_max"], 5);
    assert_eq!(exposes[2]["value_step"], 0.1);
    assert_eq!(exposes[3]["value_min"], -10);
    assert_eq!(exposes[3]["value_max"], 10);
    assert_eq!(exposes[1]["values"][0], "3.3K");
    assert_eq!(exposes[1]["values"][3], "10.0K");
    assert_eq!(exposes[7]["values"][0], "No fault");
    assert_eq!(exposes[7]["values"][2], "Overload");
    assert_eq!(
        exposes[16]["description"],
        "Virtual input — a separate button on two wires (EP3)"
    );
    assert_eq!(
        exposes[16]["values"],
        json!(["single", "double", "hold", "press", "release"])
    );
    assert_eq!(exposes[17]["value_on"], false);
    assert_eq!(exposes[17]["value_off"], true);
    assert_eq!(exposes[17]["label"], "Contact");
    assert_eq!(exposes[18]["label"], "Return to WiFi");
    assert_eq!(exposes[18]["category"], "config");
    assert_eq!(exposes[18]["access"], 3);
}

#[test]
fn multi_endpoint_thermostat_and_recovery_exposes() {
    let reg = registry();
    let dev = device("L101Ze.v2-TT");
    let def = def_of(&reg, &dev, "L101Ze.v2-TT");
    assert_eq!(
        def.endpoints.resolve(Some(&dev)),
        vec![("l1".into(), 1), ("l2".into(), 2)]
    );
    assert!(def.endpoints.multi_endpoint);
    let exposes = serde_json::to_value(def.exposes_for(Some(&dev))).unwrap();
    assert_eq!(exposes[0]["endpoint"], "l1");
    assert_eq!(exposes[16]["endpoint"], "l2");
    assert_eq!(
        exposes[2]["description"],
        "How far the temperature must deviate before the relay switches."
    );
    assert_eq!(exposes[32]["endpoint"], Json::Null);
    assert_eq!(exposes[32]["category"], "config");
    assert_eq!(exposes[32]["label"], "Return to WiFi");
}

#[test]
fn switch_and_button_exposes() {
    let reg = registry();
    let dev = device("L101Ze.v2-S");
    let def = def_of(&reg, &dev, "L101Ze.v2-S");
    assert_eq!(
        def.endpoints.resolve(Some(&dev)),
        vec![("button".into(), 3), ("l1".into(), 1)]
    );
    let exposes = serde_json::to_value(def.exposes_for(Some(&dev))).unwrap();
    assert_eq!(exposes[0]["name"], "contact");
    assert_eq!(exposes[0]["property"], "contact_button");
    assert_eq!(exposes[0]["endpoint"], "button");
    assert_eq!(exposes[0]["label"], "Contact");
    assert_eq!(exposes[0]["value_on"], false);
    assert_eq!(exposes[0]["value_off"], true);
    assert_eq!(
        exposes[2]["values"],
        json!(["Button", "Switch", "Toggle switch"])
    );
    assert_eq!(exposes[4]["name"], "contact");
    assert_eq!(exposes[4]["property"], "contact_l1");
    assert_eq!(exposes[4]["endpoint"], "l1");
    assert_eq!(
        exposes[17]["values"],
        json!([
            "single_button",
            "double_button",
            "hold_button",
            "press_button",
            "release_button",
            "single_l1",
            "double_l1",
            "hold_l1",
            "press_l1",
            "release_l1",
        ])
    );

    let plain = def_of(&reg, &device("L101Ze.v2"), "L101Ze.v2");
    assert!(!plain.endpoints.is_defined());
    assert!(!plain.endpoints.multi_endpoint);
}
