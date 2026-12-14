//! Repenic Ltd. RD-250ZG (`definitions/repenic_ltd/rd_250zg.rhai`): expected values from
//! herdsman-converters 26.139.0's repenic_ltd.ts, run in node on the same messages and values.

use serde_json::{Value as Json, json};

use super::*;
use crate::action::TimeEpoch;

fn rd_250zg(reg: &Registry) -> (Arc<Definition>, DeviceRecord) {
    let dev = device("RD-250ZG");
    (def_of(reg, &dev, "RD-250ZG"), dev)
}

/// The patterns are `[state, hour, minute, ...]` sent with the repenicPrivateE003 commands
/// (a buffer without a length); the brightness is `trunc(% * 2.54)`.
#[test]
fn rd_250zg_patterns() {
    let reg = registry();
    let (def, dev) = rd_250zg(&reg);
    let cases = [
        (
            "wakeup_pattern",
            json!({"state": "ON", "hour": 7, "minute": 30, "brightness": 50, "duration": 20}),
            1,
            vec![1, 7, 30, 127, 20, 0],
        ),
        (
            "night_pattern",
            json!({"state": "OFF", "hour": 22, "minute": 5, "brightness": 99, "end_hour": 6, "end_minute": 15}),
            2,
            vec![0, 22, 5, 251, 6, 15],
        ),
        (
            "sleep_pattern",
            json!({"state": "ON", "hour": 23, "minute": 0, "duration": 30}),
            0,
            vec![1, 23, 0, 0, 30, 0],
        ),
    ];
    for (key, value, id, bytes) in cases {
        let r = set_with(
            &reg,
            &def,
            &dev,
            json!({}),
            json!({ key: value.clone() }),
            key,
        )
        .unwrap();
        let (cluster, command, payload) = command_in(&def, &r.actions[0]);
        assert_eq!(
            (cluster, command, payload),
            ("repenicPrivateE003", id, &bytes[..]),
            "{key}"
        );
        assert_eq!(Json::Object(r.state), json!({ key: value }));
    }
}

/// Presses on cluster 0xe004: the last byte that is an action; configure sets the clock to the
/// local time since 1970.
#[test]
fn rd_250zg_actions_and_clock() {
    let reg = registry();
    let (def, dev) = rd_250zg(&reg);
    let press = |raw: &[u8]| convert(&reg, &def, &dev, raw_msg("57348", raw));
    assert_eq!(press(&[1, 2, 3, 8]), json!({"action": "double"}));
    assert_eq!(press(&[16, 4, 9]), json!({"action": "release"}));
    assert_eq!(press(&[1, 3]), json!({}));
    let clock = flat_configure(&def).into_iter().find_map(|a| match a {
        Action::WriteLocalTime(write, epoch) => Some((write_of(&write).0.to_string(), epoch)),
        _ => None,
    });
    assert_eq!(clock, Some(("genTime".to_string(), TimeEpoch::Unix)));
}
