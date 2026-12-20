//! `climate` exposes (thermostats).

use serde_json::{Value as Json, json};

use super::{
    ACCESS_SET, ACCESS_STATE, Config, access, drop_undefined, endpoint_name_or_null, feature,
    feature_of, features, kind, label_on, name, object_id_on, opt, property, state_value_template,
    text, values,
};
use devices::Fields;
use protocol::js;

pub(super) fn climate(
    expose: &Json,
    all_exposes: &[Json],
    endpoint: Option<&str>,
    entries: &mut Vec<Config>,
) {
    let numeric = |n: &str| feature_of(expose, n, "numeric");
    let enumf = |n: &str| feature_of(expose, n, "enum");
    // the first one of the expose, when it has both
    let heating = features(expose).iter().find(|f| {
        let heating = ["occupied_heating_setpoint", "current_heating_setpoint"];
        kind(f) == "numeric" && heating.contains(&name(f))
    });
    let cooling = numeric("occupied_cooling_setpoint");
    let Some(primary) = heating.or(cooling) else {
        return;
    };
    let (Some(min), Some(max)) = (primary.get("value_min"), primary.get("value_max")) else {
        return;
    };
    let Some(temperature) = feature(expose, "local_temperature") else {
        return;
    };
    let mut c = Config::new(
        "climate",
        object_id_on("climate", endpoint),
        json!({
            "name": endpoint_name_or_null(endpoint),
            "state_topic": false,
            "temperature_unit": "C",
            "temp_step": primary.get("value_step"),
            "min_temp": js::string(min),
            "max_temp": js::string(max),
            "current_temperature_topic": true,
            "current_temperature_template": state_value_template(property(temperature), None),
            "command_topic_prefix": opt(endpoint),
        }),
    );
    if let Some(mode) = enumf("system_mode") {
        let mut modes: Vec<Json> = values(mode).into_iter().filter(|v| v != "sleep").collect();
        let mp = property(mode);
        c.set("mode_state_topic", true);
        c.set("mode_state_template", state_value_template(mp, None));
        if modes.iter().any(|v| v == "emergency_heating") {
            let body = format!(
                "{{% set mode = value_json[\"{mp}\"] %}}{{{{ 'heat' if mode == 'emergency_heating' else mode }}}}"
            );
            c.set("mode_state_template", state_value_template(mp, Some(&body)));
            modes.retain(|v| v != "emergency_heating");
        }
        c.set("modes", modes);
        c.set("mode_command_topic", true);
    }
    if let Some(state) = feature(expose, "running_state") {
        let sp = property(state);
        let body = format!(
            "{{% set values = {{None:None,'idle':'idle','heat':'heating','cool':'cooling','fan_only':'fan'}} %}}{{{{ values[value_json[\"{sp}\"]] }}}}"
        );
        c.set("action_topic", true);
        c.set("action_template", state_value_template(sp, Some(&body)));
    }
    if let (Some(h), Some(cl)) = (heating, cooling) {
        c.set("temperature_low_command_topic", name(h));
        c.set(
            "temperature_low_state_template",
            state_value_template(property(h), None),
        );
        c.set("temperature_low_state_topic", true);
        c.set("temperature_high_command_topic", name(cl));
        c.set(
            "temperature_high_state_template",
            state_value_template(property(cl), None),
        );
        c.set("temperature_high_state_topic", true);
    } else {
        c.set("temperature_command_topic", name(primary));
        c.set(
            "temperature_state_template",
            state_value_template(property(primary), None),
        );
        c.set("temperature_state_topic", true);
    }
    for (feature_name, prefix) in [("fan_mode", "fan_mode"), ("swing_mode", "swing_mode")] {
        if let Some(f) = enumf(feature_name) {
            c.set(&format!("{prefix}s"), values(f));
            c.set(&format!("{prefix}_command_topic"), true);
            c.set(
                &format!("{prefix}_state_template"),
                state_value_template(property(f), None),
            );
            c.set(&format!("{prefix}_state_topic"), true);
        }
    }
    if let Some(preset) = enumf("preset") {
        c.set("preset_modes", values(preset));
        c.set("preset_mode_command_topic", "preset");
        c.set(
            "preset_mode_value_template",
            state_value_template(property(preset), None),
        );
        c.set("preset_mode_state_topic", true);
    }
    if let Some(cal) = numeric("local_temperature_calibration") {
        let mut e = Config::new(
            "number",
            object_id_on(name(cal), endpoint),
            json!({
                "name": label_on(cal, endpoint),
                "value_template": state_value_template(property(cal), None),
                "command_topic": true,
                "command_topic_prefix": opt(endpoint),
                "command_topic_postfix": property(cal),
                "device_class": "temperature_delta",
                "entity_category": "config",
            }),
        );
        if let Some(u) = text(cal, "unit").filter(|u| !u.is_empty()) {
            e.set("unit_of_measurement", u);
        }
        for (from, to) in [
            ("value_min", "min"),
            ("value_max", "max"),
            ("value_step", "step"),
        ] {
            if let Some(v) = cal.defined(from) {
                e.set(to, v.clone());
            }
        }
        drop_undefined(&mut e, &["command_topic_prefix"]);
        entries.push(e);
    }
    if let Some(demand) = numeric("pi_heating_demand") {
        let mut e = Config::new(
            "sensor",
            object_id_on(name(demand), endpoint),
            json!({
                "name": label_on(demand, endpoint),
                "value_template": state_value_template(property(demand), None),
            }),
        );
        if let Some(u) = text(demand, "unit").filter(|u| !u.is_empty()) {
            e.set("unit_of_measurement", u);
        }
        e.set("icon", "mdi:radiator");
        if access(demand) & ACCESS_SET != 0 {
            e.kind = "number".into();
            e.set("command_topic", true);
            if let Some(ep) = endpoint {
                e.set("command_topic_prefix", ep);
            }
            e.set("command_topic_postfix", property(demand));
            e.set(
                "min",
                demand.get("value_min").cloned().unwrap_or(Json::Null),
            );
            e.set(
                "max",
                demand.get("value_max").cloned().unwrap_or(Json::Null),
            );
        } else {
            e.set("entity_category", "diagnostic");
        }
        entries.push(e);
    }
    if let Some(demand) = numeric("pi_cooling_demand") {
        let mut e = Config::new(
            "sensor",
            object_id_on(name(demand), endpoint),
            json!({
                "name": label_on(demand, endpoint),
                "value_template": state_value_template(property(demand), None),
            }),
        );
        if let Some(u) = text(demand, "unit").filter(|u| !u.is_empty()) {
            e.set("unit_of_measurement", u);
        }
        e.set("entity_category", "diagnostic");
        e.set("icon", "mdi:air-conditioner");
        entries.push(e);
    }
    let state_numeric = |n: &'static str| {
        all_exposes
            .iter()
            .filter(move |e| kind(e) == "numeric" && name(e) == n && access(e) & ACCESS_STATE != 0)
    };
    // a temperature sensor of another endpoint doesn't stand for this climate's (zigbee2mqtt
    // 2.14.4)
    let temperature_sensor = state_numeric("temperature").find(|e| {
        let sensor = e.get("endpoint").and_then(Json::as_str);
        sensor.is_none() || sensor == endpoint
    });
    if let Some(local) = numeric("local_temperature")
        && temperature_sensor.is_none()
        && state_numeric("local_temperature").next().is_none()
    {
        let mut e = Config::new(
            "sensor",
            object_id_on(name(local), endpoint),
            json!({
                "name": label_on(local, endpoint),
                "value_template": state_value_template(property(local), None),
            }),
        );
        if let Some(u) = text(local, "unit").filter(|u| !u.is_empty()) {
            e.set("unit_of_measurement", u);
        }
        e.set("device_class", "temperature");
        e.set("state_class", "measurement");
        entries.push(e);
    }
    let humidities: Vec<&Json> = all_exposes
        .iter()
        .filter(|e| kind(e) == "numeric" && name(e) == "humidity" && access(e) & ACCESS_STATE != 0)
        .collect();
    let humidity = humidities
        .iter()
        .find(|e| text(e, "endpoint") == endpoint)
        .or_else(|| humidities.iter().find(|e| text(e, "endpoint").is_none()));
    if let Some(h) = humidity {
        c.set(
            "current_humidity_template",
            state_value_template(property(h), None),
        );
        c.set("current_humidity_topic", true);
    }
    drop_undefined(&mut c, &["command_topic_prefix", "temp_step"]);
    entries.push(c);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// zigbee2mqtt: `humidities.find((e) => e.endpoint === endpointName) ??
    /// humidities.find((e) => e.endpoint === undefined)`. Danfoss's Icon2 has a thermostat and a
    /// humidity sensor on each of its endpoints.
    #[test]
    fn humidity_of_its_endpoint_or_of_the_device() {
        let climate_expose = json!({"type": "climate", "endpoint": "2", "features": [
            {"type": "numeric", "name": "occupied_heating_setpoint", "endpoint": "2",
             "property": "occupied_heating_setpoint_2", "access": 7, "value_min": 5, "value_max": 35},
            {"type": "numeric", "name": "local_temperature", "endpoint": "2",
             "property": "local_temperature_2", "access": 5},
        ]});
        let device =
            json!({"type": "numeric", "name": "humidity", "property": "humidity", "access": 1});
        let on = |ep: &str| {
            json!({"type": "numeric", "name": "humidity", "endpoint": ep,
                   "property": format!("humidity_{ep}"), "access": 1})
        };
        let template = |humidities: &[Json]| {
            let mut entries = vec![];
            climate(&climate_expose, humidities, Some("2"), &mut entries);
            let climate = entries.iter().find(|c| c.kind == "climate").unwrap();
            climate.payload.get("current_humidity_template").cloned()
        };
        let reads = |property: &str| Some(json!(state_value_template(property, None)));
        assert_eq!(
            template(&[device.clone(), on("1"), on("2")]),
            reads("humidity_2")
        );
        assert_eq!(template(&[on("1"), device]), reads("humidity"));
        assert_eq!(template(&[on("1")]), None, "another thermostat's sensor");
    }
}
