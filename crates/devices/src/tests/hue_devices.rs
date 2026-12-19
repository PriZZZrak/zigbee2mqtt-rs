//! Philips Hue switches and sensors (lib/philips.ts): what the fixture of
//! [`herdsman_fixtures`](super::herdsman_fixtures) can't hold, as it depends on time or on the
//! device's endpoints.

use serde_json::{Value as Json, json};

use super::*;

fn hue(button: u8, kind: u8) -> ZclMessage {
    let data = json!({"button": button, "unknown1": 3145728, "type": kind, "unknown2": 0,
                      "time": 0, "unknown3": 0});
    msg("manuSpecificPhilips", "commandHueNotification", data)
}

/// Seconds since the press, which herdsman counts for a hold; for a release only the Tap dial
/// does (the others compare with "release", which no type is).
#[test]
fn durations_since_the_press() {
    let reg = registry();
    for (model_id, release_timed) in [("RWL020", false), ("RDM002", true), ("LGT001", false)] {
        let dev = device(model_id);
        let def = reg.find_device(&dev).expect(model_id);
        let duration = |kind| {
            let payload = convert(&reg, &def, &dev, hue(1, kind));
            payload.get("action_duration").map(Json::as_f64)
        };
        assert_eq!(duration(0), None, "{model_id}");
        for (kind, timed) in [(1, true), (2, false), (3, release_timed)] {
            let seconds = duration(kind);
            assert_eq!(seconds.is_some(), timed, "{model_id} {kind}");
            if let Some(seconds) = seconds {
                assert!((0.0..5.0).contains(&seconds.expect("a number")));
            }
        }
    }
}

/// A repeated transaction publishes nothing, except for the Twilight and the smart button.
#[test]
fn repeated_transactions() {
    let reg = registry();
    for (model_id, again) in [
        ("RWL020", json!({})),
        ("RDM001", json!({})),
        ("RDM002", json!({})),
        ("LGT001", json!({"action": "dot_press"})),
        ("ROM001", json!({"action": "press"})),
    ] {
        let dev = device(model_id);
        let def = reg.find_device(&dev).expect(model_id);
        let press = hue(1, 0);
        convert(&reg, &def, &dev, press.clone());
        assert_eq!(convert(&reg, &def, &dev, press), again, "{model_id}");
    }
}

/// `philips.m.contact()`: a get reads from the endpoint with the cluster, and a failed read is no
/// error; genOnOff is unbound, as the sensor would report each change twice.
#[test]
fn contact_sensor() {
    let reg = registry();
    let mut dev = device("SOC001");
    dev.ep_list = vec![1, 2];
    dev.endpoint_mut(2).in_cluster_list.push(0xfc06);
    let def = reg.find_device(&dev).expect("9290035639");
    let dev = Arc::new(dev);
    let meta = Meta::new(&def, &dev, reg.store(), &EMPTY, &EMPTY).for_set(&EMPTY);
    for (key, attribute) in [
        ("contact", "contact"),
        ("tamper", "tamper"),
        ("contact_last_changed", "contactLastChange"),
        ("tamper_last_changed", "tamperLastChange"),
    ] {
        let read = ZclAction::read("manuSpecificPhilipsContact", [attribute]).endpoint(Some(2));
        assert_eq!(
            reg.convert_get(&def, key, &meta).unwrap(),
            [Action::Optional(Box::new(Action::Zcl(read)))]
        );
    }
    let steps = format!("{:?}", def.configure);
    assert!(steps.contains("14400"), "4_HOURS: {steps}");
    assert!(steps.contains("Unbind"), "{steps}");
}

/// `motion_sensitivity` and `led_indication` are written to endpoint 2 of the sensors whose
/// definition names it `default`, with Signify's code.
#[test]
fn motion_sensor_configure_reads_the_settings() {
    let reg = registry();
    for model_id in ["SML001", "SML002", "SML003", "SML004"] {
        let def = reg.find(Some(model_id), None).expect(model_id);
        let reads: Vec<(Option<u8>, Vec<String>, Option<u16>)> = flat_configure(&def)
            .iter()
            .filter_map(|a| match a {
                Action::Zcl(ZclAction::Read {
                    endpoint,
                    cluster,
                    attributes,
                    manufacturer_code,
                    ..
                }) if cluster == "msOccupancySensing" => {
                    Some((*endpoint, attributes.clone(), *manufacturer_code))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            reads,
            [
                (Some(2), vec!["pirOToUDelay".into()], None),
                (Some(2), vec!["motionSensitivity".into()], Some(0x100b)),
            ],
            "{model_id}"
        );
    }
}
