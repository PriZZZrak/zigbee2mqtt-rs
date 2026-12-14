//! LibraSoft visspoint-io4 (hc 26.139.0): pulse times per channel kept in the device meta, ON
//! sent as On With Timed Off and the relay state read back after the pulse. Values from
//! herdsman's converters run on the same requests.

use serde_json::json;

use super::*;
use crate::converters::cluster_command;
use protocol::zcl::specific::gen_on_off::{Off, OnWithTimedOff};

fn timed(ontime: u16) -> Action {
    cluster_command(OnWithTimedOff {
        ctrlbits: 0,
        ontime,
        offwaittime: 0,
    })
}

#[test]
fn visspoint_io4_pulses() {
    let reg = registry();
    let def = reg
        .find(Some("visspoint-io4"), None)
        .expect("visspoint-io4");
    let io: &[u16] = &[0x0006, 0x000f];
    let mut dev = with_endpoints(
        device("visspoint-io4"),
        &[(1, io, &[]), (2, io, &[]), (3, io, &[]), (4, io, &[])],
    );
    dev.meta = data(json!({"visspointTrigger": {"2": 0.5}}));
    // the converter as publish.ts calls it for `<device>/<endpoint>/set`
    let set = |state: Json, ep: &str, message: Json| {
        let (state, message) = (data(state), data(message));
        let key = message.keys().next().expect("key").clone();
        set_routed_with(&reg, &def, &dev, Some(ep), &state, &message, &key).map(|(r, _)| r)
    };
    let pulse = |ep: &str, ontime: u16, ms: u64| {
        let key = format!("pulseReadTimer_{ep}");
        vec![
            timed(ontime),
            Action::CancelTimers { key: key.clone() },
            Action::Timer {
                key,
                ms,
                action: Box::new(Action::Optional(Box::new(native_read(
                    "genOnOff",
                    &["onOff"],
                )))),
            },
        ]
    };

    // the stored pulse time, an explicit on_time, the published state as the fallback
    let r = set(json!({}), "2", json!({"state": "ON"})).unwrap();
    assert_eq!(r.actions, pulse("2", 5, 2500));
    assert!(r.state.is_empty());
    let r = set(json!({}), "2", json!({"state": "ON", "on_time": 3})).unwrap();
    assert_eq!(r.actions, pulse("2", 30, 5000));
    let r = set(json!({"trigger_1": 1.5}), "1", json!({"state": "ON"})).unwrap();
    assert_eq!(r.actions, pulse("1", 15, 3500));
    let r = set(json!({}), "2", json!({"state": "OFF"})).unwrap();
    assert_eq!(
        r.actions,
        vec![
            cluster_command(Off {}),
            Action::CancelTimers {
                key: "pulseReadTimer_2".into()
            }
        ]
    );
    assert_eq!(Json::Object(r.state), json!({"state": "OFF"}));

    // `trigger` only stores the value, in the device meta
    let r = set(json!({}), "3", json!({"trigger": "1.26"})).unwrap();
    assert_eq!(Json::Object(r.state), json!({"trigger": 1.3}));
    assert_eq!(
        r.actions,
        vec![Action::set_device_field(
            DeviceField::Meta("visspointTrigger".into()),
            json!({"2": 0.5, "3": 1.3})
        )]
    );
    for bad in [json!(0.05), json!("abc")] {
        let e = set(json!({}), "3", json!({ "trigger": bad })).unwrap_err();
        let shown = bad.as_str().map_or(bad.to_string(), String::from);
        assert!(
            format!("{e:#}").contains(&format!(
                "trigger must be 0 (plain switching) or a number of seconds from 0.1 to 6553, got '{shown}'"
            )),
            "{e:#}"
        );
    }

    // the stored pulse time is published when the state doesn't show it
    let report = |ep: u8, state: Json| {
        let mut m = msg("genOnOff", "attributeReport", json!({"onOff": 1}));
        m.endpoint = ep;
        convert_in(&reg, &def, &dev, state, m)
    };
    assert_eq!(
        report(3, json!({})),
        json!({"state_3": "ON", "trigger_3": 0})
    );
    assert_eq!(
        report(2, json!({"trigger_2": 0.5})),
        json!({"state_2": "ON"})
    );
    assert_eq!(
        report(2, json!({})),
        json!({"state_2": "ON", "trigger_2": 0.5})
    );
}
