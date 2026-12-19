//! FP400: what goes on over several messages. `fixtures/fp400_steps.txt` has what
//! herdsman-converters 26.139.0 sent and returned for the same steps in node: per step its
//! title with the result, the requests (` m`: with the Lumi manufacturer code) and
//! `device.meta`.

use std::collections::BTreeMap;

use model::database::{BindRecord, BindTarget, EndpointRecord};
use protocol::types::Ieee;
use serde_json::json;

use super::*;
use crate::tests::live::{Answer, Failed, Live};
use crate::utils::advance_clock;

const STEPS: &str = include_str!("../fixtures/fp400_steps.txt");
const FAILED: Answer = Err(Failed("no answer", None));
const MASK: &str =
    "0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f";

/// A sensor whose endpoint 3 has the configuration cluster too.
fn fp400() -> Live {
    let mut dev = DeviceRecord {
        ieee_addr: Ieee(0x54ef_4410_0065_4321),
        ep_list: (1..=10).collect(),
        ..device("lumi.models.4447_8295")
    };
    dev.endpoints = BTreeMap::from_iter(dev.ep_list.iter().map(|ep| {
        let in_cluster_list = match ep {
            1 => vec![0, 3, 0x406, 0xfc0a, 0xfc0b, 0xfc0c, 0x80],
            2 => vec![0x400],
            3 => vec![0x406, 0xfc0a, 0xfc0b, 0x80],
            _ => vec![0x406, 0xfc0b, 0x80],
        };
        let endpoint = EndpointRecord {
            in_cluster_list,
            ..Default::default()
        };
        (*ep, endpoint)
    }));
    Live::new(dev)
}

/// `value` as the node script prints it: without spaces, the lists of bytes as hexadecimal.
fn text(value: &Json) -> String {
    fn hex(value: &Json) -> Json {
        match value {
            Json::Array(list) if list.len() == 40 => {
                let bytes: Vec<u8> = serde_json::from_value(value.clone()).expect("bytes");
                json!(protocol::js::buffer::hex(&bytes))
            }
            Json::Array(list) => list.iter().map(hex).collect(),
            Json::Object(map) => map.iter().map(|(k, v)| (k.clone(), hex(v))).collect(),
            other => other.clone(),
        }
    }
    hex(value).to_string()
}

/// A request as the node script prints it.
fn line(request: &Action) -> String {
    let (request, default_response) = match request {
        Action::Zcl(request) => (request, false),
        Action::WithOptions { options, action } => (&**action, options.default_response),
        other => panic!("unexpected {other:?}"),
    };
    let (cluster, endpoint) = request.target();
    let to = format!("{} {cluster}", endpoint.expect("an endpoint"));
    let with = |code: &Option<u16>| if code.is_some() { " m" } else { "" };
    match request {
        ZclAction::Read {
            attributes,
            manufacturer_code,
            ..
        } => format!(
            "read {to} {}{}",
            attributes.join(","),
            with(manufacturer_code)
        ),
        ZclAction::Write { attributes, .. } => {
            assert!(default_response);
            let values = (attributes.iter())
                .map(|(id, t, v)| (id.clone(), json!({"value": v, "type": t})))
                .collect();
            let options = r#"{"manufacturerCode":4447,"disableDefaultResponse":false}"#;
            format!("write {to} {} {options}", Json::Object(values))
        }
        ZclAction::Bind { .. } => format!("bind {to}"),
        ZclAction::ConfigureReporting { items, .. } => {
            let [item] = items.as_slice() else {
                panic!("one attribute: {items:?}");
            };
            let (min, max, change) = (item.min, item.max, &item.change);
            format!("report {to} {} {min} {max} {change}", item.attribute)
        }
        ZclAction::Command(command) => {
            let (CommandKey::Name(name), CommandPayload::Params(params)) =
                (&command.command, &command.payload)
            else {
                panic!("a named command: {command:?}");
            };
            let params = text(&Json::Object(params.clone()));
            let code = with(&command.manufacturer_code);
            format!("command {to} {name} {params}{code}")
        }
        other => panic!("unexpected {other:?}"),
    }
}

/// The step `title` of the fixture: its result, its requests and the meta after it.
fn step(title: &str) -> (Option<&'static str>, Vec<&'static str>, Json) {
    let steps = STEPS.split("## ").filter_map(|step| step.split_once('\n'));
    let (head, body) = steps
        .filter(|(head, _)| *head == title || head.starts_with(&format!("{title} ")))
        .min_by_key(|(head, _)| head.len())
        .unwrap_or_else(|| panic!("no step '{title}'"));
    let mut lines: Vec<&str> = body.lines().collect();
    let meta = lines
        .pop()
        .and_then(|l| l.strip_prefix("   meta "))
        .expect("the meta");
    let result = head[title.len()..].strip_prefix(' ');
    (result, lines, serde_json::from_str(meta).expect("JSON"))
}

/// The requests and the meta of the step `title`.
fn assert_step(live: &mut Live, title: &str) {
    let (_, requests, meta) = step(title);
    let sent: Vec<String> = live.requests().iter().map(line).collect();
    assert_eq!(sent, requests, "{title}");
    assert_eq!(Json::Object(live.dev.meta.clone()), meta, "{title}");
}

/// [`assert_step`], and what a `/set` gave.
fn assert_set(live: &mut Live, title: &str, key: &str, value: Json) {
    let result = match live.set(key, value) {
        Ok(state) if state == json!({}) => "null".to_string(),
        Ok(state) => state.to_string(),
        Err(e) => json!(format!("ERR {e}")).to_string(),
    };
    assert_eq!(Some(result.as_str()), step(title).0, "{title}");
    assert_step(live, title);
}

fn reads(request: &Action, attribute: &str) -> bool {
    matches!(request, Action::Zcl(ZclAction::Read { attributes, .. })
        if attributes.iter().any(|a| a == attribute))
}

/// An answer with the zones' endpoints to the request for them.
macro_rules! zones {
    ($($id:literal),*) => {
        |request| reads(request, "childEndpointList")
            .then(|| Ok(json!({"childEndpointList": [$($id),*]})))
    };
}

fn with_meta(live: &mut Live, meta: Json) {
    live.dev.meta = data(meta);
}

fn configure(live: &mut Live) {
    live.configure().expect("configured");
}

/// What configure sends after the plain attributes, for the steps without them.
fn skip_attributes(live: &mut Live, title: &str) {
    let mut requests = live.requests();
    let first = requests
        .iter()
        .position(|r| matches!(r, Action::WithOptions { .. }));
    requests.drain(..first.expect("the write"));
    let sent: Vec<String> = requests.iter().map(line).collect();
    let (_, expected, meta) = step(title);
    assert_eq!(sent, expected, "{title}");
    assert_eq!(Json::Object(live.dev.meta.clone()), meta, "{title}");
}

#[test]
fn configure_shares_the_reporting_entries_out() {
    let mut live = fp400();
    live.answer = zones!(5, 3, 1, 2);
    configure(&mut live);
    assert_step(&mut live, "configure");

    with_meta(&mut live, json!({"fp400ReportedEndpoints": [2, 3, 4]}));
    live.answer = |request| {
        let light = matches!(request, Action::Zcl(r @ ZclAction::ConfigureReporting { .. })
            if r.target().1 == Some(2));
        (light || reads(request, "childEndpointList")).then_some(FAILED)
    };
    configure(&mut live);
    skip_attributes(&mut live, "unknown zones, light fails");

    with_meta(&mut live, json!({"fp400ReportedEndpoints": [2, 3, 4]}));
    live.answer = |request| match request {
        Action::WithOptions { .. } => Some(FAILED),
        Action::Zcl(r @ ZclAction::Bind { .. }) if r.target().1 == Some(4) => Some(FAILED),
        request => zones!(4, 6)(request),
    };
    configure(&mut live);
    skip_attributes(&mut live, "zone gone, bind fails");
}

const ROOM_POLL: usize = 0;
const TRACKING_POLL: usize = 1;
const ZONES_POLL: usize = 2;

#[test]
fn what_is_not_reported_is_polled() {
    let mut live = fp400();
    let interval = registry().find_device(&live.dev).expect("definition");
    let options = data(json!({"tracking": true}));
    for poll in &interval.poll {
        assert_eq!(poll.interval(&options).expect("an interval"), Some(60));
    }
    with_meta(
        &mut live,
        json!({"fp400ReportedEndpoints": [2, 3], "fp400ReportingZones": [3]}),
    );
    live.poll(ROOM_POLL);
    assert_step(&mut live, "room, light reported");
    with_meta(&mut live, json!({}));
    live.answer = |request| reads(request, "humanCount").then_some(FAILED);
    live.poll(ROOM_POLL);
    assert_step(&mut live, "room, light polled");

    live.poll(TRACKING_POLL);
    assert_step(&mut live, "tracking off");
    live.options = options;
    live.poll(TRACKING_POLL);
    assert_step(&mut live, "tracking on");
    assert_eq!(live.warnings(), [""; 0]);
}

#[test]
fn the_zones_poll_follows_changed_zones() {
    let mut live = fp400();
    with_meta(
        &mut live,
        json!({"fp400ReportedEndpoints": [2, 3], "fp400ReportingZones": [3]}),
    );
    live.answer = zones!(3);
    live.poll(ZONES_POLL);
    assert_step(&mut live, "zones first");
    live.poll(ZONES_POLL);
    assert_step(&mut live, "zones again");
    live.answer = zones!(3, 4);
    live.poll(ZONES_POLL);
    assert_step(&mut live, "zones changed, not bound");
    // the coordinator of these tests
    let target = BindTarget::Endpoint {
        ieee: Ieee(0),
        endpoint: 1,
    };
    let bind = BindRecord {
        cluster: 0x406,
        target,
    };
    live.dev.endpoint_mut(1).binds.push(bind);
    live.poll(ZONES_POLL);
    assert_step(&mut live, "zones changed, bound");
    live.answer = |_| Some(FAILED);
    live.poll(ZONES_POLL);
    assert_step(&mut live, "all fails");
}

#[test]
fn a_zone_is_changed_or_created() {
    let mut live = fp400();
    let zone = |id: Json, mask: &str| json!({"zone_id": id, "mask_hex": mask});
    let status = |status: u8| Ok(json!({"status": status}));
    live.answers = [status(0)].into();
    assert_set(
        &mut live,
        "zone updated",
        "native_zone",
        zone(json!(2), MASK),
    );
    live.answers = [status(1), status(0)].into();
    let mut disabled = zone(json!("3"), MASK);
    disabled["enabled"] = json!(false);
    assert_set(&mut live, "zone created", "native_zone", disabled);
    live.answers = [status(1), status(137)].into();
    let mut disabled = zone(json!(2), &format!("{MASK}0"));
    disabled["enabled"] = json!(0);
    assert_set(&mut live, "zone refused", "native_zone", disabled);
    live.answers = [FAILED].into();
    assert_set(&mut live, "no answer", "native_zone", zone(json!(2), MASK));
    live.answers = [status(0), FAILED].into();
    assert_set(&mut live, "removed", "native_zone_remove", json!(2));
    live.answers = [status(1)].into();
    assert_set(&mut live, "not removed", "native_zone_remove", json!("7"));
}

#[test]
fn only_a_whole_zone_list_is_published() {
    let mut live = fp400();
    let bytes = protocol::js::buffer::hex_decode;
    let zone = |id: u8, cells: &str, enabled: u8, kind: u8| {
        json!([{"elmType": 0x20, "elmVal": id}, {"elmType": kind, "elmVal": 0},
               {"elmType": 0x41, "elmVal": bytes(cells)}, {"elmType": 0x10, "elmVal": enabled}])
    };
    let first = zone(1, MASK, 1, 0x30);
    let mut cut = first.clone();
    cut.as_array_mut().expect("a list").pop();
    for (title, zones, endpoint) in [
        (
            "list",
            json!([first, zone(2, &"ff".repeat(40), 0, 0x30)]),
            1,
        ),
        ("empty", json!([]), 1),
        ("short", json!([first, zone(2, "ff", 0, 0x30)]), 1),
        ("type", json!([zone(1, MASK, 1, 0x20)]), 1),
        ("cut", json!([cut]), 1),
        ("ep3", json!([first]), 3),
    ] {
        let mut list = msg("aqaraFp400Config", "readResponse", json!({"zones": zones}));
        list.endpoint = endpoint;
        let expected = step(title).0.expect("a result");
        let expected: Json = serde_json::from_str(expected).expect("JSON");
        assert_eq!(live.receive(&list), expected, "{title}");
    }
}

#[test]
fn targets_are_published_once_a_second() {
    let mut live = fp400();
    live.options = data(json!({"tracking": true}));
    for (title, ids, wait) in [
        ("t1", vec![1], 0),
        ("t2", vec![2], 900),
        ("t3", vec![1, 2], 0),
        ("t4", vec![3, 4], 900),
        ("t5", vec![3, 4], 100),
    ] {
        advance_clock(wait);
        let count = u8::try_from(ids.len()).expect("a few");
        let mut raw = vec![0x1c, 0x5f, 0x11, 7, 0x8b, 0, 0, 0x4c, count, 0];
        for id in ids {
            raw.extend([3, 0, 0x20, id, 0x29, 1, 0, 0x29, 2, 0]);
        }
        let mut frame = msg("aqaraFp400Location", "raw", json!({}));
        frame.raw = raw;
        let expected = step(title).0.expect("a result");
        let expected: Json = serde_json::from_str(expected).expect("JSON");
        assert_eq!(live.receive(&frame), expected, "{title}");
    }
}

/// The occupancy in a 0x8A frame also starts the timers of `no_occupancy_since`, as it goes
/// through the `occupancy` converter in herdsman.
#[test]
fn synced_values_reach_the_responders() {
    let mut live = fp400();
    live.options = data(json!({"no_occupancy_since": [10]}));
    let mut frame = msg("msOccupancySensing", "raw", json!({}));
    frame.raw = vec![0x1c, 0x5f, 0x11, 7, 0x8a, 0, 0, 0x18, 0];
    assert_eq!(live.receive(&frame), json!({"occupancy_1": false}));
    let mut report = msg(
        "msOccupancySensing",
        "attributeReport",
        json!({"occupancy": 0}),
    );
    let timers = |live: &Live| -> Vec<(String, u64)> {
        (live.timers().iter())
            .map(|(k, ms)| ((*k).to_string(), *ms))
            .collect()
    };
    let synced = timers(&live);
    assert!(!synced.is_empty());
    let mut reported = fp400();
    reported.options = live.options.clone();
    report.endpoint = 1;
    reported.receive(&report);
    assert_eq!(synced, timers(&reported));
}
