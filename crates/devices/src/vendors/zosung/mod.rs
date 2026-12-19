//! Zosung IR blasters (`lib/zosung.ts`): UFO-R11, ZS05, ZS06, ZG-IR01.
//!
//! An IR code travels over the custom cluster `zosungIRTransmit` in chunks the receiver asks for,
//! in either direction: Code00 announces it (and its length), Code01 acknowledges that, each
//! Code02 asks for a chunk, which Code03 brings, Code04 ends the transfer and Code05 acknowledges
//! the end. [`transfer`] answers the device's commands, [`send`] starts the transfers of a `/set`,
//! [`message`] builds the JSON message a transfer carries and reads learned codes.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Weak};

use anyhow::Result;
use parking_lot::Mutex;
use protocol::types::Ieee;
use protocol::zcl::{buffalo, dt};
use serde_json::{Value as Json, json};

use crate::{CustomCluster, DeviceStore, Extend, StoreScope, ZclAction};

mod message;
mod send;
mod transfer;

pub use send::{tz_ir_code_to_send, tz_learn_ir_code};
pub use transfer::{
    fz_send_ir_code_00, fz_send_ir_code_01, fz_send_ir_code_02, fz_send_ir_code_03,
    fz_send_ir_code_04, fz_send_ir_code_05,
};

const TRANSMIT: &str = "zosungIRTransmit";
const CONTROL: &str = "zosungIRControl";

/// `zosungExtend.addZosungIRTransmitCluster`
pub fn ir_transmit_cluster() -> Extend {
    let uint = |name: &str, data_type: u8| {
        let max: u32 = match data_type {
            dt::UINT8 => 0xff,
            dt::UINT16 => 0xffff,
            _ => 0xffff_ffff,
        };
        json!({"name": name, "type": data_type, "max": max})
    };
    let command = |name: &str, id: u8, parameters: Vec<Json>| json!({"name": name, "ID": id, "parameters": parameters});
    let announcement = || {
        vec![
            uint("seq", dt::UINT16),
            uint("length", dt::UINT32),
            uint("unk1", dt::UINT32),
            uint("unk2", dt::UINT16),
            uint("unk3", dt::UINT8),
            uint("cmd", dt::UINT8),
            uint("unk4", dt::UINT16),
        ]
    };
    let mut acknowledgement = announcement();
    acknowledgement.insert(0, uint("zero", dt::UINT8));
    let chunk = || {
        vec![
            uint("zero", dt::UINT8),
            uint("seq", dt::UINT16),
            uint("position", dt::UINT32),
            json!({"name": "msgpart", "type": dt::OCTET_STR}),
            uint("msgpartcrc", dt::UINT8),
        ]
    };
    let end = || vec![uint("seq", dt::UINT16), uint("zero", dt::UINT16)];
    CustomCluster::from_herdsman(json!({
        "name": TRANSMIT,
        "ID": 0xed00,
        "attributes": {},
        "commands": {
            "zosungSendIRCode00": command("zosungSendIRCode00", 0, announcement()),
            "zosungSendIRCode01": command("zosungSendIRCode01", 1, acknowledgement),
            "zosungSendIRCode02": command("zosungSendIRCode02", 2, vec![
                uint("seq", dt::UINT16), uint("position", dt::UINT32), uint("maxlen", dt::UINT8),
            ]),
            "zosungSendIRCode03": command("zosungSendIRCode03", 3, chunk()),
            "zosungSendIRCode04": command("zosungSendIRCode04", 4, vec![
                uint("zero0", dt::UINT8), uint("seq", dt::UINT16), uint("zero1", dt::UINT16),
            ]),
            "zosungSendIRCode05": command("zosungSendIRCode05", 5, end()),
        },
        "commandsResponse": {
            "zosungSendIRCode03Resp": command("zosungSendIRCode03Resp", 3, chunk()),
            "zosungSendIRCode05Resp": command("zosungSendIRCode05Resp", 5, end()),
        },
    }))
    .into()
}

/// `zosungExtend.addZosungIRControlCluster`
pub fn ir_control_cluster() -> Extend {
    CustomCluster::from_herdsman(json!({
        "name": CONTROL,
        "ID": 0xe004,
        "attributes": {},
        "commands": {
            // a JSON string with a command
            "zosungControlIRCommand00": {"name": "zosungControlIRCommand00", "ID": 0,
                                         "parameters": [{"name": "data", "type": buffalo::BUFFER}]},
        },
        "commandsResponse": {},
    }))
    .into()
}

/// `zosungSendIRCode0<n>` to `endpoint` (`None`: a group).
fn transmit(endpoint: Option<u8>, command: &str, params: Json) -> ZclAction {
    ZclAction::named_command(TRANSMIT, command, params)
        .endpoint(endpoint)
        .disable_default_response(true)
}

/// `zosungControlIRCommand00` with `{"study": ..}`: 0 starts learning a code, 1 stops it.
fn study(endpoint: Option<u8>, stop: bool) -> ZclAction {
    let data = format!(r#"{{"study":{}}}"#, u8::from(stop));
    let params = json!({"data": data.as_bytes()});
    ZclAction::named_command(CONTROL, "zosungControlIRCommand00", params)
        .endpoint(endpoint)
        .disable_default_response(true)
}

/// What an endpoint's transfers keep (herdsman's `globalStore` `seq`, `irMessageInfo` and
/// `irPendingSend`).
#[derive(Default)]
struct EndpointState {
    /// The last sequence number given to a code sent.
    seq: Option<u16>,
    message: Option<Message>,
    pending: Option<Arc<PendingSend>>,
}

/// The code in transfer.
struct Message {
    seq: u16,
    data: MessageData,
}

enum MessageData {
    /// The message to send, in UTF-16 code units: herdsman's lengths and positions are those of
    /// a JavaScript string.
    Sending(Vec<u16>),
    /// The learned code received so far, `length` bytes when it is complete.
    Receiving { length: usize, received: Vec<u8> },
}

impl EndpointState {
    /// `messagesGet`: the code in transfer, which must have this sequence number; without one,
    /// `None` for 0.
    fn message(&mut self, seq: u16) -> Result<Option<&mut MessageData>> {
        let expected = self.message.as_ref().map_or(0, |m| m.seq);
        if expected != seq {
            anyhow::bail!("Unexpected sequence value (expected: {expected} current: {seq}).");
        }
        Ok(self.message.as_mut().map(|m| &mut m.data))
    }

    /// `messagesClear`
    fn clear_message(&mut self, seq: u16) -> Result<()> {
        self.message(seq)?;
        self.message = None;
        Ok(())
    }
}

/// Runs `f` on the state of a device's endpoint.
fn with_endpoint<R>(
    store: &DeviceStore,
    ieee: Ieee,
    endpoint: u8,
    f: impl FnOnce(&mut EndpointState) -> R,
) -> R {
    store.with(ieee, "zosung", |m: &mut HashMap<u8, EndpointState>| {
        f(m.entry(endpoint).or_default())
    })
}

/// A code being sent by a `/set`, which waits until the device has it (herdsman's
/// `irPendingSend`).
#[derive(Default)]
struct PendingSend(Mutex<Progress>);

#[derive(Default)]
struct Progress {
    /// The parameters of the announcement (Code00).
    announcement: Json,
    /// The device asked for the first chunk.
    started: bool,
    /// The announcement is repeated until then.
    repeating: bool,
    result: Option<std::result::Result<(), String>>,
}

impl PendingSend {
    fn announce(&self, params: Json) {
        self.0.lock().announcement = params;
    }

    fn announcement(&self) -> Json {
        self.0.lock().announcement.clone()
    }

    fn started(&self) -> bool {
        self.0.lock().started
    }

    fn start(&self) {
        self.0.lock().started = true;
    }

    /// Whether repeating the announcement has to be started.
    fn start_repeating(&self) -> bool {
        let mut p = self.0.lock();
        !p.started && !std::mem::replace(&mut p.repeating, true)
    }

    /// Whether the device still has to be told about the code.
    fn unanswered(&self) -> bool {
        let p = self.0.lock();
        !p.started && p.result.is_none()
    }

    /// Ends the wait; like a promise, the first result stays.
    fn settle(&self, result: std::result::Result<(), String>) {
        self.0.lock().result.get_or_insert(result);
    }

    fn result(&self) -> Option<std::result::Result<(), String>> {
        self.0.lock().result.clone()
    }
}

/// The requests waiting for the IR queue, in order.
type Queue = VecDeque<Weak<()>>;

/// A place in herdsman's `irQueue`, which runs one IR send or learn at a time over all devices:
/// simultaneous transfers stall them. It is given up when dropped too (a request that failed).
#[derive(Clone)]
struct Turn(Arc<()>);

impl Turn {
    fn take(store: &DeviceStore) -> Self {
        let turn = Arc::new(());
        Self::with_queue(store, |queue| queue.push_back(Arc::downgrade(&turn)));
        Self(turn)
    }

    fn with_queue<R>(store: &DeviceStore, f: impl FnOnce(&mut Queue) -> R) -> R {
        store.with_in(&StoreScope::Named("zosung".into()), "ir_queue", f)
    }

    /// Whether every request before this one is done.
    fn is_next(&self, store: &DeviceStore) -> bool {
        Self::with_queue(store, |queue| {
            queue.retain(|t| t.strong_count() > 0);
            queue.front().is_some_and(|t| self.is(t))
        })
    }

    fn give_up(&self, store: &DeviceStore) {
        Self::with_queue(store, |queue| queue.retain(|t| !self.is(t)));
    }

    fn is(&self, other: &Weak<()>) -> bool {
        std::ptr::eq(Arc::as_ptr(&self.0), other.as_ptr())
    }
}
