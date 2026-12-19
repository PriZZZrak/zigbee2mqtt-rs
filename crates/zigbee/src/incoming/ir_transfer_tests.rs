//! Zosung IR blasters against the core: a `/set` that waits for the device to fetch the code
//! while its messages are answered, one at a time over all devices. The messages expected are
//! herdsman-converters 26.139.0's for the same `/set` values.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value as Json, json};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::Source;
use crate::test_support::{Sleepy, TestHost, test_core_on};
use crate::{Host, Zigbee};
use devices::{Action, ConvertTarget, Payload};
use protocol::types::{EntityId, Ieee};

/// UFO-R11
const MOES: Ieee = Ieee(0x0015_8d00_0123_4567);
/// ZG-IR01
const HOBEIAN: Ieee = Ieee(0x0015_8d00_0123_4568);

const TRANSMIT: u16 = 0xed00;
const CONTROL_STOP: &[u8] = br#"{"study":1}"#;

fn nwk(ieee: Ieee) -> u16 {
    if ieee == MOES { 0x1001 } else { 0x1002 }
}

struct Setup {
    core: Arc<Zigbee>,
    host: Arc<TestHost>,
    link: Sleepy,
}

impl Setup {
    fn new(name: &str) -> Self {
        let record = |ieee: Ieee, model: &str, manufacturer: &str| {
            json!({
                "id": 2, "type": "Router", "ieeeAddr": ieee, "nwkAddr": nwk(ieee),
                "manufName": manufacturer, "modelId": model, "epList": [1],
                "endpoints": {"1": {"epId": 1, "inClusterList": [0, 0xe004, 0xed00], "outClusterList": []}},
                "interviewCompleted": true, "meta": {"configured": 1}
            })
        };
        let records = [
            record(MOES, "TS1201", "_TZ3290_j37rooaxrcdcqo5n"),
            record(HOBEIAN, "ZG-IR01", "HOBEIAN"),
        ];
        let link = Sleepy::default();
        let (core, host) = test_core_on(&format!("ir-{name}"), &records, Some(link.link()));
        link.wake(true);
        Self { core, host, link }
    }

    /// `/set` `{key: value}` in the background: its end, with the error.
    fn set(&self, ieee: Ieee, key: &str, value: &Json) -> JoinHandle<Result<(), String>> {
        let c = self.core.clone();
        let dev = c.device(ieee).unwrap();
        let def = c.definition_for(&dev).unwrap();
        let index = def
            .to_zigbee
            .iter()
            .position(|t| t.keys.iter().any(|k| k == key));
        let message = Payload::from_iter([(key.to_string(), value.clone())]);
        let cx = self.host.converter_context(EntityId::Device(ieee));
        let set = cx
            .meta(&def, &dev)
            .for_set(&message)
            .with_target(ConvertTarget::Endpoint(Some(1)));
        let result = (c.registry()).run_set(&def, index.expect("converter"), key, value, &set);
        let actions: Vec<Action> = result.expect("a valid value").actions;
        tokio::spawn(async move {
            for a in actions {
                c.execute(ieee, &a).await.map_err(|e| e.to_string())?;
            }
            Ok(())
        })
    }

    /// The device sends a command (`answer`: a response command) of the transmit cluster.
    fn device_sends(&self, ieee: Ieee, command: u8, answer: bool, payload: &[u8]) {
        let from = Source {
            nwk: nwk(ieee),
            endpoint: 1,
            lqi: 100,
            group: 0,
            broadcast: false,
        };
        let control = if answer { 0x19 } else { 0x11 };
        let frame = [&[control, 1, command], payload].concat();
        self.core.handle_zcl(from, TRANSMIT, &frame);
    }

    /// The cluster specific commands sent since the last call (not the core's default
    /// responses): ID and payload.
    async fn sent(&self) -> Vec<(u8, Vec<u8>)> {
        settle().await;
        let frames = self.link.take_delivered().into_iter();
        frames
            .filter(|f| f[0] & 0x03 == 0x01)
            .map(|f| {
                assert_eq!(f[0], 0x11, "no default response: {f:x?}");
                (f[2], f[3..].to_vec())
            })
            .collect()
    }

    /// Plays the device fetching the code announced: the message it gets.
    async fn fetch(&self, ieee: Ieee, seq: u16) -> String {
        let [(0, announced)] = &self.sent().await[..] else {
            panic!("no announcement");
        };
        assert_eq!(announced[..2], seq.to_le_bytes());
        assert_eq!(announced[6..], [0, 0, 0, 0, 0x04, 0xe0, 1, 2, 0, 0]);
        let length = u32::from_le_bytes(announced[2..6].try_into().unwrap());
        self.device_sends(ieee, 1, false, &[&[0][..], announced].concat());
        assert!(self.sent().await.is_empty());
        let mut message = vec![];
        while message.len() < length as usize {
            let position = u32::try_from(message.len()).unwrap().to_le_bytes();
            let request = [&seq.to_le_bytes()[..], &position, &[0x38]].concat();
            self.device_sends(ieee, 2, false, &request);
            let [(3, chunk)] = &self.sent().await[..] else {
                panic!("no chunk");
            };
            assert_eq!(chunk[1..3], seq.to_le_bytes());
            assert_eq!(chunk[3..7], position);
            let (part, crc) = chunk[8..].split_at(chunk[7].into());
            assert_eq!(crc, [part.iter().fold(0u8, |s, b| s.wrapping_add(*b))]);
            message.extend_from_slice(part);
        }
        String::from_utf8(message).unwrap()
    }

    /// The device has the whole code; the end is acknowledged.
    async fn complete(&self, ieee: Ieee, seq: u16) {
        self.device_sends(ieee, 4, false, &[0, seq.to_le_bytes()[0], 0, 0, 0]);
        let ack = vec![seq.to_le_bytes()[0], 0, 0, 0];
        assert_eq!(self.sent().await, [(5, ack)]);
    }
}

async fn settle() {
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
}

const CODE: &str =
    r#"{"key_num":1,"delay":300,"key1":{"num":1,"freq":38000,"type":1,"key_code":"AAECAw=="}}"#;

/// The `/set` is done when the device has the code, which takes the next sequence number.
#[tokio::test(start_paused = true)]
async fn a_set_waits_until_the_device_has_the_code() {
    let t = Setup::new("send");
    for seq in 0..2 {
        let set = t.set(MOES, "ir_code_to_send", &json!("AAECAw=="));
        assert_eq!(t.fetch(MOES, seq).await, CODE);
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(!set.is_finished());
        assert!(
            t.sent().await.is_empty(),
            "not announced again once fetched"
        );
        t.complete(MOES, seq).await;
        assert_eq!(set.await.unwrap(), Ok(()));
    }
}

/// herdsman's `irQueue`: the next code, and learning one, wait for the transfer, on any device.
#[tokio::test(start_paused = true)]
async fn one_transfer_at_a_time_over_all_devices() {
    let t = Setup::new("queue");
    let first = t.set(MOES, "ir_code_to_send", &json!("AAECAw=="));
    let second = t.set(
        HOBEIAN,
        "ir_emitter",
        &json!({"timings": [9000, -4500, 560, 560]}),
    );
    let learn = t.set(MOES, "learn_ir_code", &json!("ON"));
    assert_eq!(t.fetch(MOES, 0).await, CODE);
    t.complete(MOES, 0).await;
    assert_eq!(first.await.unwrap(), Ok(()));

    tokio::time::sleep(Duration::from_millis(100)).await;
    // ZG-IR01 takes Home Assistant's timings as a Broadlink code
    let broadlink = CODE.replace("AAECAw==", "JgAGAAABKJQSEg0F");
    assert_eq!(t.fetch(HOBEIAN, 0).await, broadlink);
    assert!(!learn.is_finished());
    t.complete(HOBEIAN, 0).await;
    assert_eq!(second.await.unwrap(), Ok(()));
    assert_eq!(learn.await.unwrap(), Ok(()));
    assert_eq!(t.sent().await, [(0, br#"{"study":0}"#.to_vec())]);

    // ZG-IR01's sequence number is always 0
    let again = t.set(HOBEIAN, "ir_code_to_send", &json!("AAECAw=="));
    // the end of the previous transfer once more, before this one started
    settle().await;
    t.device_sends(HOBEIAN, 4, false, &[0, 0, 0, 0, 0]);
    assert_eq!(t.fetch(HOBEIAN, 0).await, CODE);
    t.complete(HOBEIAN, 0).await;
    assert_eq!(again.await.unwrap(), Ok(()));
}

/// A device that doesn't answer fails the `/set` after 8 s, and the next one takes its turn.
#[tokio::test(start_paused = true)]
async fn an_unanswered_code_times_out() {
    let t = Setup::new("timeout");
    let start = Instant::now();
    let first = t.set(MOES, "ir_code_to_send", &json!("AAECAw=="));
    let second = t.set(MOES, "ir_code_to_send", &json!("AAECAw=="));
    tokio::time::sleep(Duration::from_millis(7900)).await;
    assert_eq!(t.sent().await.len(), 1, "announced once without a Code01");
    assert_eq!(
        first.await.unwrap(),
        Err("IR transmission timed out".to_string())
    );
    let waited = start.elapsed().as_millis();
    assert!((8000..8100).contains(&waited), "{waited} ms");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(t.fetch(MOES, 1).await, CODE);
    t.complete(MOES, 1).await;
    assert_eq!(second.await.unwrap(), Ok(()));
}

/// A device that accepted the code without asking for it is told again every 2 s, until it asks
/// or the `/set` gives up.
#[tokio::test(start_paused = true)]
async fn the_announcement_is_repeated_until_the_first_chunk() {
    let t = Setup::new("repeat");
    let set = t.set(MOES, "ir_code_to_send", &json!("AAECAw=="));
    let announcement = t.sent().await;
    assert_eq!(announcement.len(), 1);
    // the device takes a moment to answer
    tokio::time::sleep(Duration::from_millis(60)).await;
    let accepted = [&[0][..], &announcement[0].1].concat();
    t.device_sends(MOES, 1, false, &accepted);
    t.device_sends(MOES, 1, false, &accepted);
    for _ in 0..3 {
        tokio::time::sleep(Duration::from_millis(2001)).await;
        assert_eq!(t.sent().await, announcement);
    }
    assert!(set.await.unwrap().is_err());
    tokio::time::sleep(Duration::from_secs(10)).await;
    let late = t.sent().await.len();
    assert_eq!(late, 0, "not after the timeout");
}

/// A code that can't be sent fails the `/set` with the request's error.
#[tokio::test(start_paused = true)]
async fn an_undeliverable_code_fails_at_once() {
    let t = Setup::new("undeliverable");
    t.link.wake(false);
    let start = Instant::now();
    let error = t
        .set(MOES, "ir_code_to_send", &json!("AAECAw=="))
        .await
        .unwrap()
        .unwrap_err();
    assert!(error.contains("MAC_NO_ACK"), "{error}");
    assert!(start.elapsed() < Duration::from_secs(8));
}

/// A learned code: fetched in chunks, published with its timings, which are cleared after 500 ms.
#[tokio::test(start_paused = true)]
async fn a_learned_code_is_fetched_and_published() {
    let t = Setup::new("learn");
    let code: Vec<u8> = [&[3, 0x28, 0x23, 0x94, 0x11, 0x20, 3, 1, 1, 2][..], &[0; 50]].concat();
    let length = u8::try_from(code.len()).unwrap();
    let announcement = [3, 0, length, 0, 0, 0, 0, 0, 0, 0, 0x04, 0xe0, 1, 2, 0, 0];
    t.device_sends(MOES, 0, false, &announcement);
    assert_eq!(
        t.sent().await,
        [
            (1, [&[0][..], &announcement].concat()),
            (2, vec![3, 0, 0, 0, 0, 0, 0x38]),
        ]
    );
    let chunk = |position: u8, part: &[u8], crc: u8| {
        let len = u8::try_from(part.len()).unwrap();
        let head = [0, 3, 0, position, 0, 0, 0, len];
        t.device_sends(MOES, 3, true, &[&head[..], part, &[crc]].concat());
    };
    let crc = |part: &[u8]| part.iter().fold(0u8, |s, b| s.wrapping_add(*b));
    let (first, rest) = code.split_at(0x38);
    chunk(0, first, crc(first).wrapping_add(1));
    chunk(4, first, crc(first));
    assert!(t.sent().await.is_empty(), "a wrong CRC, a wrong position");
    chunk(0, first, crc(first));
    assert_eq!(t.sent().await, [(2, vec![3, 0, 0x38, 0, 0, 0, 0x38])]);
    chunk(0x38, rest, crc(rest));
    assert_eq!(t.sent().await, [(4, vec![0, 3, 0, 0, 0])]);
    t.host.take_published();
    t.device_sends(MOES, 5, true, &[3, 0, 0, 0]);
    let state = t.host.state(EntityId::Device(MOES));
    let learned = protocol::js::buffer::base64(&code);
    assert_eq!(state["learned_ir_code"], json!(learned));
    let timings = &state["learned_ir_timings"];
    assert_eq!(timings["modulation"], json!(38000));
    assert_eq!(
        timings["timings"].as_array().unwrap()[..4],
        [9000, -4500, 9000, -404]
    );
    assert!(timings["timestamp"].is_i64());
    assert_eq!(t.sent().await, [(0, CONTROL_STOP.to_vec())]);
    tokio::time::sleep(Duration::from_millis(501)).await;
    settle().await;
    let state = t.host.state(EntityId::Device(MOES));
    assert_eq!(state["learned_ir_timings"], json!(""));
    assert_eq!(state["learned_ir_code"], json!(learned));
}
