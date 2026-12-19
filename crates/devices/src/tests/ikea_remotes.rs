//! IKEA remotes, motion sensor and air purifier (lib/ikea.ts): what the fixture of
//! [`herdsman_fixtures`](super::herdsman_fixtures) can't hold: timers, configure by firmware and
//! the Home Assistant discovery payload.

use serde_json::{Value as Json, json};

use super::*;
use crate::CustomReadResponse;

fn motion(ctrlbits: u8, ontime: u16) -> ZclMessage {
    let data = json!({"ctrlbits": ctrlbits, "ontime": ontime, "offwaittime": 0});
    msg("genOnOff", "commandOnWithTimedOff", data)
}

/// `tradfriOccupancy()`: occupied for `ontime` tenths of a second, or the `occupancy_timeout`
/// option; 0 never clears it, and stops a running timer.
#[test]
fn motion_sensor_clears_the_occupancy() {
    let reg = registry();
    let dev = Arc::new(device("TRADFRI motion sensor"));
    let def = reg.find_device(&dev).expect("E1525/E1745");
    let respond = |m: &ZclMessage, options: Json| {
        let options = data(options);
        let meta = Meta::new(&def, &dev, reg.store(), &options, &EMPTY);
        reg.respond(&def, m, &meta)
    };
    let cancel = Action::CancelTimers {
        key: "occupancy_1".into(),
    };
    let timer = |ms| Action::Timer {
        key: "occupancy_1".into(),
        ms,
        action: Box::new(Action::PublishState(data(json!({"occupancy": false})))),
    };
    // bright light in night mode without a timer running: nothing
    assert_eq!(respond(&motion(1, 1800), json!({})), []);
    assert_eq!(
        respond(&motion(0, 1800), json!({})),
        [cancel.clone(), timer(180_000)]
    );
    // while it runs, motion counts in bright light too
    assert_eq!(
        respond(&motion(1, 600), json!({})),
        [cancel.clone(), timer(60_000)]
    );
    assert_eq!(
        respond(&motion(0, 1800), json!({"occupancy_timeout": 1.5})),
        [cancel.clone(), timer(1500)]
    );
    assert_eq!(
        respond(&motion(0, 1800), json!({"occupancy_timeout": 0})),
        [cancel]
    );
    assert_eq!(respond(&motion(1, 1800), json!({})), []);
}

/// `styrbarCommandOn()`: the "on" the STYRBAR sends within 700 ms of an arrow's release is no
/// press.
#[test]
fn styrbar_on_after_an_arrow() {
    let reg = registry();
    let dev = device("Remote Control N2");
    let def = reg.find_device(&dev).expect("E2001/E2002/E2313");
    let on = || convert(&reg, &def, &dev, msg("genOnOff", "commandOn", json!({})));
    assert_eq!(on(), json!({"action": "on"}));
    let release = msg(
        "genScenes",
        "commandTradfriArrowRelease",
        json!({"value": 500}),
    );
    convert(&reg, &def, &dev, release);
    assert_eq!(on(), json!({}));
}

/// `ikeaConfigureStyrbar()`: binds only from firmware 2.4.0 (a loose semver).
#[test]
fn styrbar_binds_from_firmware_2_4_0() {
    let reg = registry();
    let def = reg.find(Some("Remote Control N2"), None).expect("STYRBAR");
    let binds = |sw: Option<&str>| -> Vec<String> {
        let dev = DeviceRecord {
            sw_build_id: sw.map(Into::into),
            ..device("Remote Control N2")
        };
        (def.configure.iter())
            .filter(|a| is_for_device(a))
            .flat_map(|a| device_actions(&reg, &def, &dev, &EMPTY, a))
            .filter_map(|a| match a {
                Action::Zcl(ZclAction::Bind {
                    endpoint: Some(1),
                    cluster,
                    to: None,
                }) => Some(cluster),
                _ => None,
            })
            .collect()
    };
    let all = ["genOnOff", "genLevelCtrl", "genScenes"];
    assert_eq!(binds(Some("2.4.0")), all);
    assert_eq!(binds(Some("2.4.5")), all);
    for sw in [None, Some("2.3.14"), Some("1.0.024"), Some("24")] {
        assert!(binds(sw).is_empty(), "{sw:?}");
    }
}

/// `handleAppVersionReadRequest()`
#[test]
fn remote_gets_a_high_app_version() {
    let def = registry()
        .find(Some("TRADFRI remote control"), None)
        .expect("E1524/E1810");
    assert_eq!(def.read_response, Some(CustomReadResponse::AppVersion));
}

/// The fan's percentage in Home Assistant is the current speed: `fan_mode` may be "auto".
#[test]
fn air_purifier_percentage_in_home_assistant() {
    let reg = registry();
    let def = reg
        .find(Some("STARKVIND Air purifier"), None)
        .expect("E2007");
    let hook = |payload: Json| {
        let mut p = data(payload);
        reg.override_ha_discovery(&def, &mut p, &EMPTY).unwrap();
        Json::Object(p)
    };
    let topic = "zigbee2mqtt/purifier/set/fan_mode";
    let template = "{% if \"fan_speed\" in value_json %}{{ value_json[\"fan_speed\"] }}{% endif %}";
    assert_eq!(
        hook(json!({"percentage_command_topic": topic, "percentage_value_template": "x"})),
        json!({"percentage_command_topic": topic, "percentage_value_template": template})
    );
    let sensor = json!({"state_topic": "zigbee2mqtt/purifier"});
    assert_eq!(hook(sensor.clone()), sensor);
}
