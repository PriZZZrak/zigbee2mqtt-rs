//! Salus iT600 (definitions/salus_controls/base/it600.rhai): the thermostats SQ610NH /
//! SQ610RFNH and the wiring centre KL08RF. Records, writes and the time sync follow
//! salus_controls.ts of herdsman-converters 26.139.0.

use serde_json::{Value as Json, json};

use super::*;
use crate::{Answer, encode_response};

const CLUSTER: &str = "manuSpecificSalusIt600";

fn thermostat(reg: &Registry, model: &str) -> (Arc<Definition>, DeviceRecord) {
    let dev = with_endpoints(device(model), &[(9, &[0, 0xfc00], &[])]);
    let def = def_of(reg, &dev, model);
    (def, dev)
}

/// The command ID and the payload of each answer of the iT600 cluster, encoded with the
/// definition's clusters.
fn answers(def: &Definition, actions: &[Action]) -> Vec<(u8, Vec<u8>)> {
    actions
        .iter()
        .map(|a| match a {
            Action::Zcl(ZclAction::Response {
                cluster,
                answer:
                    Answer::Command {
                        command,
                        payload,
                        tsn: None,
                    },
                ..
            }) => {
                assert_eq!(cluster, CLUSTER);
                encode_response(&def.clusters(), cluster, 0xfc00, command, payload).unwrap()
            }
            other => panic!("not an iT600 answer: {other:?}"),
        })
        .collect()
}

/// The written commands without their handles, and the handles.
fn writes(def: &Definition, actions: &[Action]) -> (Vec<Vec<u8>>, Vec<u8>) {
    answers(def, actions)
        .into_iter()
        .map(|(id, payload)| {
            assert_eq!(id, 0x32, "write");
            (payload[1..].to_vec(), payload[0])
        })
        .unzip()
}

fn set_in(
    reg: &Registry,
    (def, dev): (&Definition, &DeviceRecord),
    state: Json,
    message: Json,
) -> anyhow::Result<SetResult> {
    let key = data(message.clone()).keys().next().cloned().expect("a key");
    set_with(reg, def, dev, state, message, &key)
}

/// A record (`0x71`) of 50 bytes: 21.50 °C, setpoint 20.00 °C, heat, heating, locked, 45 %,
/// battery level 3 (50 %).
fn record() -> Vec<u8> {
    let mut r = vec![0; 50];
    r[0] = 0x71;
    r[3] = 2;
    r[4..6].copy_from_slice(&[0x21, 0x50]);
    r[9..11].copy_from_slice(&[0x20, 0x00]);
    r[15] = 4;
    r[17] = 1;
    r[23] = 1;
    r[24] = 0x45;
    r[49] = 3;
    r
}

#[test]
fn it600_records() {
    let reg = registry();
    let state = |model: &str, payload: Vec<u8>| {
        let (def, dev) = thermostat(&reg, model);
        let m = msg(CLUSTER, "commandRecord", json!({ "payload": payload }));
        convert(&reg, &def, &dev, m)
    };
    let full = json!({
        "current_heating_setpoint": 20, "local_temperature": 21.5, "system_mode": "heat",
        "running_state": "heat", "child_lock": "LOCK", "humidity": 45, "battery": 50,
    });
    assert_eq!(state("SQ610RFNH", record()), full);
    // the hardwired one has no battery
    let mut mains = full.clone();
    mains.as_object_mut().unwrap().remove("battery");
    assert_eq!(state("SQ610NH", record()), mains);

    // off (3 = 7) wins over cool (15 = 3); idle, unlocked; 12.34 is no reading; a battery level
    // past the table is left out
    let mut r = record();
    r[3] = 7;
    r[15] = 3;
    r[17] = 0;
    r[23] = 0;
    r[4..6].copy_from_slice(&[0x12, 0x34]);
    r[49] = 6;
    assert_eq!(
        state("SQ610RFNH", r.clone()),
        json!({
            "current_heating_setpoint": 20, "system_mode": "off", "running_state": "idle",
            "child_lock": "UNLOCK", "humidity": 45,
        })
    );
    r[3] = 2;
    assert_eq!(state("SQ610RFNH", r.clone())["system_mode"], "cool");
    // only records 0x71
    r[0] = 0x70;
    assert_eq!(state("SQ610RFNH", r), json!({}));
}

#[test]
fn it600_writes() {
    let reg = registry();
    let (def, dev) = thermostat(&reg, "SQ610RFNH");
    let td = (&*def, &dev);
    let r = set_in(&reg, td, json!({}), json!({"system_mode": "off"})).unwrap();
    let (sent, first) = writes(&def, &r.actions);
    let first = first[0];
    assert_eq!(sent, [b"B20\x07".to_vec()]);
    assert_eq!(r.state, data(json!({"system_mode": "off"})));
    // permanent hold, then heat (4) or cool (3); each write takes the next handle
    let r = set_in(&reg, td, json!({}), json!({"system_mode": "cool"})).unwrap();
    let (sent, handles) = writes(&def, &r.actions);
    assert_eq!(sent, [b"B20\x02".to_vec(), b"B48\x03".to_vec()]);
    assert_eq!(handles, [first + 1, first + 2]);

    // half degrees + 0x20: the heating setpoint, the cooling one in cool mode (of the message,
    // else of the state)
    let r = set_in(
        &reg,
        td,
        json!({}),
        json!({"current_heating_setpoint": 21.3}),
    )
    .unwrap();
    assert_eq!(writes(&def, &r.actions).0, [b"B34\x4b".to_vec()]);
    assert_eq!(r.state, data(json!({"current_heating_setpoint": 21.5})));
    let cool = json!({"system_mode": "cool"});
    let r = set_in(&reg, td, cool, json!({"current_heating_setpoint": 18})).unwrap();
    assert_eq!(writes(&def, &r.actions).0, [b"B33\x44".to_vec()]);
    let message = json!({"current_heating_setpoint": 18, "system_mode": "heat"});
    let r = set_in(&reg, td, json!({"system_mode": "cool"}), message).unwrap();
    assert_eq!(writes(&def, &r.actions).0, [b"B34\x44".to_vec()]);
    let e = set_in(
        &reg,
        td,
        json!({}),
        json!({"current_heating_setpoint": "x"}),
    )
    .unwrap_err();
    assert!(
        e.to_string()
            .contains("'current_heating_setpoint' is not a number, got string (x)"),
        "{e}"
    );

    let r = set_in(&reg, td, json!({}), json!({"child_lock": "LOCK"})).unwrap();
    let mut lock = b"B03\x00\x00\x41".to_vec();
    lock.extend([0; 10]);
    assert_eq!(writes(&def, &r.actions).0, [lock]);
    assert_eq!(r.state, data(json!({"child_lock": "LOCK"})));
}

/// The handle counts 1..=127 and starts over.
#[test]
fn it600_write_handles_wrap() {
    let reg = registry();
    let (def, dev) = thermostat(&reg, "SQ610NH");
    let handles: Vec<u8> = (0..128)
        .map(|_| {
            let r = set_in(&reg, (&def, &dev), json!({}), json!({"system_mode": "off"}));
            writes(&def, &r.unwrap().actions).1[0]
        })
        .collect();
    assert_eq!(handles[..3], [1, 2, 3]);
    assert_eq!(handles[126..], [127, 1]);
}

/// The zones pair through the wiring centre's network address, which KL08RF keeps at start.
#[test]
fn it600_wiring_centre_zones() {
    let reg = registry();
    let (def, dev) = thermostat(&reg, "SQ610RFNH");
    let zones = |value: Json| {
        set_in(
            &reg,
            (&def, &dev),
            json!({}),
            json!({ "wiring_centre_zones": value }),
        )
    };
    let e = zones(json!([1])).unwrap_err().to_string();
    assert!(
        e.contains("Wiring centre (KL08RF) has to join first"),
        "{e}"
    );

    // KL08RF reports no modelId: a router of Computime with endpoint 8
    let centre = DeviceRecord {
        model_id: None,
        manuf_name: Some("Computime".into()),
        nwk_addr: 0x5a17,
        ..with_endpoints(device("x"), &[(8, &[0, 0xfc00], &[])])
    };
    let mut centre = centre;
    centre.endpoint_mut(8).prof_id = Some(260);
    let kl08rf = reg.find_device(&centre).expect("KL08RF");
    assert_eq!(kl08rf.model, "KL08RF");
    let centre = Arc::new(centre);
    let empty = Payload::new();
    let meta = Meta::new(&kl08rf, &centre, reg.store(), &empty, &empty);
    // an announce before start keeps nothing, as herdsman
    let announce = reg.event_actions(&kl08rf, DeviceEvent::Announce, &meta);
    assert_eq!(answers(&kl08rf, &announce).len(), 1, "the time sync");
    assert!(zones(json!([1])).is_err());
    reg.event_actions(&kl08rf, DeviceEvent::Start, &meta);

    let r = zones(json!([1, "3", 9, 0.5])).unwrap();
    let mut args = vec![0x00, 0x11, 0x01, 0x00, 0x17, 0x5a, 0xfe, 0x01];
    args.extend([0; 25]);
    args[8] = 1;
    args[10] = 1;
    args[16] = 1;
    let mut expected = b"B47".to_vec();
    expected.extend(args);
    assert_eq!(writes(&def, &r.actions).0, [expected]);
    assert!(r.state.is_empty());
    let e = zones(json!(3)).unwrap_err().to_string();
    assert!(
        e.contains("'wiring_centre_zones' is not an array, got number (3)"),
        "{e}"
    );
}

/// The answer to a sync request, and the one sent on announce / a successful interview to the
/// device's endpoint: the device number, the local time in seconds since 2000, 24-hour clock.
#[test]
fn it600_time_sync() {
    let reg = registry();
    let (def, dev) = thermostat(&reg, "SQ610RFNH");
    let dev = Arc::new(dev);
    let empty = Payload::new();
    let meta = Meta::new(&def, &dev, reg.store(), &empty, &empty);
    let request = ZclMessage {
        endpoint: 9,
        ..msg(CLUSTER, "commandSyncRequest", json!({"payload": [0x20]}))
    };
    let responses = reg.respond(&def, &request, &meta);
    let check = |actions: &[Action]| {
        let [(id, payload)] = &answers(&def, actions)[..] else {
            panic!("one answer: {actions:?}");
        };
        let offset = i64::from(chrono::Local::now().offset().local_minus_utc());
        let now = chrono::Utc::now().timestamp() - 946_684_800 + offset;
        let seconds = i64::from(u32::from_le_bytes(payload[2..6].try_into().unwrap()));
        assert_eq!(*id, 0x81);
        assert!((now - seconds).abs() <= 1, "{seconds} vs {now}");
        assert_eq!(
            (&payload[..2], &payload[6..]),
            (
                &[0x20, 0][..],
                &[0x02, 13, 0, 0xff, 0xff, 0xff, 0xff, 0x31, 0][..]
            )
        );
    };
    check(&responses);
    let Action::Zcl(ZclAction::Response { endpoint, .. }) = &responses[0] else {
        unreachable!()
    };
    assert_eq!(*endpoint, Some(9));
    let interview = reg.event_actions(&def, DeviceEvent::InterviewSuccessful, &meta);
    check(&interview);
    check(&reg.event_actions(&def, DeviceEvent::Announce, &meta));
    // only on a successful interview
    assert!(
        reg.event_actions(&def, DeviceEvent::Interview, &meta)
            .is_empty()
    );
    // not without the endpoint
    let other = Arc::new(with_endpoints(device("SQ610RFNH"), &[(1, &[0], &[])]));
    let meta = Meta::new(&def, &other, reg.store(), &empty, &empty);
    assert!(
        reg.event_actions(&def, DeviceEvent::Announce, &meta)
            .is_empty()
    );
}

/// The gateway's genBasic: the coordinator answers reads of manufacturerName and modelId with
/// "Computime" / "SAU2AG1" (addGatewayBasic).
#[test]
fn it600_gateway_basic() {
    let reg = registry();
    let (def, _) = thermostat(&reg, "SQ610NH");
    let basic = def
        .custom_clusters
        .iter()
        .find(|c| c.name == "genBasic")
        .expect("genBasic");
    let defaults: Vec<_> = (basic.attributes.iter())
        .map(|a| (a.id, a.max_len, a.default.clone()))
        .collect();
    assert_eq!(
        defaults,
        [
            (0x0004, Some(32), Some(json!("Computime"))),
            (0x0005, Some(32), Some(json!("SAU2AG1"))),
        ]
    );
    let it600 = def
        .custom_clusters
        .iter()
        .find(|c| c.name == CLUSTER)
        .expect("iT600");
    assert_eq!((it600.id, it600.manufacturer_code), (0xfc00, Some(4216)));
}
