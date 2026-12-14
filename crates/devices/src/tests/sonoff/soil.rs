//! SS-Z2N (hc 26.139.0): comfort thresholds that keep their order and the statuses derived from
//! them, as herdsman's `ssZ2nThresholdConvertSet` / `ssZ2nClassifyStatus` compute them.

use serde_json::json;

use super::*;

fn set(state: Json, key: &str, value: Json) -> anyhow::Result<SetResult> {
    let reg = registry();
    let dev = device("SS-Z2N");
    let def = def_of(&reg, &dev, "SS-Z2N");
    set_with(&reg, &def, &dev, state, json!({ key: value }), key)
}

#[test]
fn thresholds_write_and_classify() {
    let r = set(
        json!({"comfort_temperature_max": 30, "temperature": 5}),
        "comfort_temperature_min",
        json!(10),
    )
    .unwrap();
    let (cluster, (attribute, _, value), _) = write_of(&r.actions[0]);
    assert_eq!(
        (cluster, attribute.as_str(), value),
        (
            "customClusterEwelink",
            "comfortTemperatureMin",
            &json!(1000)
        )
    );
    assert_eq!(
        r.state,
        data(json!({"comfort_temperature_min": 10, "temperature_status": "Low"}))
    );
    // without the pair: no status
    let r = set(json!({}), "comfort_humidity_max", json!(40)).unwrap();
    assert_eq!(r.state, data(json!({"comfort_humidity_max": 40})));
    let r = set(
        json!({"temperature": 3}),
        "frost_protection_temperature",
        json!(5),
    )
    .unwrap();
    let (_, (attribute, _, value), _) = write_of(&r.actions[0]);
    assert_eq!(
        (attribute.as_str(), value),
        ("frostProtectionTemperature", &json!(500))
    );
    assert_eq!(
        r.state,
        data(json!({"frost_protection_temperature": 5, "frost_risk_status": "Risk"}))
    );
}

#[test]
fn an_inverted_threshold_is_published_back_and_fails() {
    let r = set(
        json!({"comfort_temperature_max": 30, "comfort_temperature_min": 8}),
        "comfort_temperature_min",
        json!(30),
    )
    .unwrap();
    assert_eq!(
        r.actions,
        [
            Action::PublishState(data(json!({"comfort_temperature_min": 30}))),
            Action::Wait { ms: 400 },
            Action::PublishState(data(json!({"comfort_temperature_min": 8}))),
            Action::Fail("invalid threshold (comfort_temperature_min must be lower than comfort_temperature_max)".into()),
        ]
    );
    assert!(r.state.is_empty());
    // no current value: only the error
    let r = set(
        json!({"comfort_humidity_min": 20}),
        "comfort_humidity_max",
        json!(20),
    )
    .unwrap();
    assert_eq!(
        r.actions,
        [Action::Fail(
            "invalid threshold (comfort_humidity_max must be higher than comfort_humidity_min)"
                .into()
        )]
    );
}

#[test]
fn statuses_follow_the_reports() {
    let reg = registry();
    let dev = device("SS-Z2N");
    let def = def_of(&reg, &dev, "SS-Z2N");
    let state = data(
        json!({"comfort_temperature_min": 8, "comfort_temperature_max": 32, "frost_protection_temperature": 5,
                            "comfort_humidity_min": 15, "comfort_humidity_max": 30}),
    );
    let dev = Arc::new(dev);
    let meta = Meta::new(&def, &dev, reg.store(), &EMPTY, &state);
    let report =
        |cluster: &str, v: i64| msg(cluster, "attributeReport", json!({ "measuredValue": v }));
    let out = Json::Object(reg.convert_from_zigbee(
        &def,
        &report("msTemperatureMeasurement", 450),
        &meta,
    ));
    assert_eq!(
        out,
        json!({"temperature": 4.5, "temperature_status": "Low", "frost_risk_status": "Risk"})
    );
    let out = Json::Object(reg.convert_from_zigbee(
        &def,
        &report("msTemperatureMeasurement", 3200),
        &meta,
    ));
    assert_eq!(
        out,
        json!({"temperature": 32, "temperature_status": "Normal", "frost_risk_status": "Normal"})
    );
    let out = Json::Object(reg.convert_from_zigbee(&def, &report("msSoilMoisture", 3150), &meta));
    assert_eq!(
        out,
        json!({"soil_moisture": 31.5, "humidity_status": "High"})
    );
}
