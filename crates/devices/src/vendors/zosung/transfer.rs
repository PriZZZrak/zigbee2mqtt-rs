//! `fzZosung`: the answers to the device's commands during a transfer. Each converter is an
//! extend of a `fromZigbee` converter, which publishes the learned code, and the responder that
//! sends the answer.

use std::sync::Arc;

use anyhow::{Result, anyhow, bail};
use protocol::js::{self, buffer};
use serde_json::{Value as Json, json};

use super::{
    EndpointState, Message, MessageData, PendingSend, TRANSMIT, message, study, transmit,
    with_endpoint,
};
use crate::{
    Action, Extend, Fields, FromZigbee, FzImpl, MessageType, Meta, Payload, PayloadExt, ReadThen,
    RespondImpl, Responder, SetResult, ZclMessage,
};

/// The bytes the device and herdsman ask for at once when receiving.
const RECEIVE_CHUNK: u8 = 0x38;
/// The characters sent at once.
const SEND_CHUNK: usize = 0x32;
/// Herdsman allocates what the device announces; a code is a few kilobytes at most.
const MAX_LENGTH: u64 = 0x10000;

/// The converter of one command: `convert` gives the state, `respond` the answer. An error is
/// logged, as zigbee2mqtt logs a converter that throws.
fn converter(
    command: &str,
    convert: fn(&ZclMessage, &Meta) -> Option<Payload>,
    respond: fn(&ZclMessage, &Meta) -> Result<Vec<Action>>,
) -> Extend {
    let types = vec![MessageType::Command(command.into())];
    Extend {
        from_zigbee: vec![FromZigbee {
            cluster: TRANSMIT.into(),
            types: types.clone(),
            options: vec![],
            convert: FzImpl::Native(Arc::new(convert)),
        }],
        responders: vec![Responder {
            cluster: TRANSMIT.into(),
            types,
            respond: RespondImpl::Native(Arc::new(move |msg, meta| {
                respond(msg, meta).unwrap_or_else(|e| {
                    tracing::error!("Exception while calling fromZigbee converter: {e}");
                    vec![]
                })
            })),
        }],
        ..Default::default()
    }
}

fn no_state(_: &ZclMessage, _: &Meta) -> Option<Payload> {
    None
}

/// `fzZosung.zosung_send_ir_code_00`: the device has a learned code
pub fn fz_send_ir_code_00() -> Extend {
    converter("zosungSendIRCode00", no_state, on_announcement)
}

/// `fzZosung.zosung_send_ir_code_01`: the device takes the code announced
pub fn fz_send_ir_code_01() -> Extend {
    converter("zosungSendIRCode01", no_state, on_accepted)
}

/// `fzZosung.zosung_send_ir_code_02`: the device asks for a chunk
pub fn fz_send_ir_code_02() -> Extend {
    converter("zosungSendIRCode02", no_state, on_chunk_request)
}

/// `fzZosung.zosung_send_ir_code_03`: a chunk of a learned code
pub fn fz_send_ir_code_03() -> Extend {
    converter("zosungSendIRCode03Resp", no_state, on_chunk)
}

/// `fzZosung.zosung_send_ir_code_04`: the device has the whole code
pub fn fz_send_ir_code_04() -> Extend {
    converter("zosungSendIRCode04", no_state, on_sent)
}

/// `fzZosung.zosung_send_ir_code_05`: the end of a learned code, which is published
pub fn fz_send_ir_code_05() -> Extend {
    converter("zosungSendIRCode05Resp", learned_code, on_learned)
}

fn seq(msg: &ZclMessage) -> Result<u16> {
    let seq = msg.data.get_u64("seq").and_then(|s| u16::try_from(s).ok());
    seq.ok_or_else(|| anyhow!("no sequence number"))
}

/// Runs `f` on the state of the message's endpoint.
fn with_state<R>(msg: &ZclMessage, meta: &Meta, f: impl FnOnce(&mut EndpointState) -> R) -> R {
    with_endpoint(meta.store, meta.device.ieee_addr, msg.endpoint, f)
}

/// The next chunk from `position`.
fn request_chunk(msg: &ZclMessage, seq: u16, position: usize) -> Action {
    let params = json!({"seq": seq, "position": position, "maxlen": RECEIVE_CHUNK});
    transmit(Some(msg.endpoint), "zosungSendIRCode02", params).into()
}

fn on_announcement(msg: &ZclMessage, meta: &Meta) -> Result<Vec<Action>> {
    let seq = seq(msg)?;
    let length = msg.data.get_u64("length").unwrap_or(0);
    if length > MAX_LENGTH {
        bail!("IR code of {length} bytes is too long");
    }
    let data = MessageData::Receiving {
        length: usize::try_from(length)?,
        received: vec![],
    };
    with_state(msg, meta, |s| s.message = Some(Message { seq, data }));
    let mut params = msg.data.clone();
    params.insert("zero".into(), json!(0));
    Ok(vec![
        transmit(
            Some(msg.endpoint),
            "zosungSendIRCode01",
            Json::Object(params),
        )
        .into(),
        request_chunk(msg, seq, 0),
    ])
}

fn on_accepted(msg: &ZclMessage, meta: &Meta) -> Result<Vec<Action>> {
    let seq = seq(msg)?;
    let pending = with_state(msg, meta, |s| {
        s.message(seq)?;
        anyhow::Ok(s.pending.clone())
    })?;
    Ok(match pending {
        Some(pending) if pending.start_repeating() => {
            vec![repeat_announcement(msg.endpoint, pending)]
        }
        _ => vec![],
    })
}

/// The announcement again every 2 s, until the device asks for the first chunk.
fn repeat_announcement(endpoint: u8, pending: Arc<PendingSend>) -> Action {
    let again = Action::for_device(move |_, _, _| {
        if !pending.unanswered() {
            return vec![];
        }
        vec![
            repeat_announcement(endpoint, pending.clone()),
            announce(Some(endpoint), pending.clone()),
        ]
    });
    Action::Timer {
        key: format!("zosung_ir_send_{endpoint}"),
        ms: 2000,
        action: Box::new(again),
    }
}

/// Code00, whose failure ends the wait for the transfer.
pub(super) fn announce(endpoint: Option<u8>, pending: Arc<PendingSend>) -> Action {
    let command = transmit(endpoint, "zosungSendIRCode00", pending.announcement());
    let sent = ReadThen::with_cx(Some(command), move |cx| {
        if let Some(e) = cx.error {
            pending.settle(Err(e.into()));
        }
        Ok(SetResult::default())
    });
    sent.optional().into()
}

fn on_chunk_request(msg: &ZclMessage, meta: &Meta) -> Result<Vec<Action>> {
    let seq = seq(msg)?;
    let position = msg.data.get_u64("position").unwrap_or(0);
    let chunk = with_state(msg, meta, |s| {
        let Some(data) = s.message(seq)? else {
            return Ok(None);
        };
        let MessageData::Sending(text) = data else {
            bail!("The device asks for an IR code it is sending");
        };
        let start = usize::try_from(position)?.min(text.len());
        let end = (start + SEND_CHUNK).min(text.len());
        let chunk = text[start..end].to_vec();
        if let Some(pending) = &s.pending {
            pending.start();
        }
        Ok(Some(chunk))
    })?;
    let Some(chunk) = chunk else {
        return Ok(vec![]);
    };
    let crc = chunk.iter().map(|c| u32::from(*c)).sum::<u32>() % 0x100;
    let params = json!({
        "zero": 0,
        "seq": seq,
        "position": position,
        "msgpart": String::from_utf16_lossy(&chunk).as_bytes(),
        "msgpartcrc": crc,
    });
    Ok(vec![
        transmit(Some(msg.endpoint), "zosungSendIRCode03", params).into(),
    ])
}

fn on_sent(msg: &ZclMessage, meta: &Meta) -> Result<Vec<Action>> {
    let (seq, endpoint) = (seq(msg)?, msg.endpoint);
    let pending = with_state(msg, meta, |s| s.pending.clone());
    if pending.as_ref().is_some_and(|p| !p.started()) {
        // left over from a previous transfer (ZG-IR01 always uses sequence number 0)
        tracing::debug!("Ignoring Code04 before the first chunk request (seq:{seq})");
        return Ok(vec![]);
    }
    let end = transmit(
        Some(endpoint),
        "zosungSendIRCode05",
        json!({"seq": seq, "zero": 0}),
    );
    let acknowledged = ReadThen::with_cx(Some(end), move |cx| {
        let settle = |result| {
            if let Some(pending) = &pending {
                pending.settle(result);
            }
        };
        if let Some(e) = cx.error {
            settle(Err(e.into()));
            bail!("{e}");
        }
        let ieee = cx.meta.device.ieee_addr;
        with_endpoint(cx.meta.store, ieee, endpoint, |s| s.clear_message(seq))?;
        settle(Ok(()));
        Ok(SetResult::default())
    });
    Ok(vec![acknowledged.optional().into()])
}

fn on_chunk(msg: &ZclMessage, meta: &Meta) -> Result<Vec<Action>> {
    let seq = seq(msg)?;
    let part = buffer::from_values(
        msg.data
            .get("msgpart")
            .and_then(Json::as_array)
            .map_or(&[], Vec::as_slice),
    );
    let next = with_state(msg, meta, |s| {
        let (length, received) = match s.message(seq)? {
            None => return Ok(None),
            Some(MessageData::Receiving { length, received }) => (*length, received),
            Some(MessageData::Sending(_)) => bail!("{}", unexpected_position(msg, None)),
        };
        if msg.data.get_u64("position") != u64::try_from(received.len()).ok() {
            bail!("{}", unexpected_position(msg, Some(received.len())));
        }
        let crc = part.iter().map(|b| u64::from(*b)).sum::<u64>() % 0x100;
        let expected = msg.data.get_u64("msgpartcrc").unwrap_or(0);
        if crc != expected {
            bail!("Invalid msg part CRC: {crc} expecting: {expected}.");
        }
        received.extend_from_slice(&part);
        received.truncate(length);
        Ok(Some((received.len(), received.len() < length)))
    })?;
    Ok(match next {
        None => vec![],
        Some((position, true)) => vec![request_chunk(msg, seq, position)],
        Some((_, false)) => {
            let params = json!({"zero0": 0, "seq": seq, "zero1": 0});
            vec![transmit(Some(msg.endpoint), "zosungSendIRCode04", params).into()]
        }
    })
}

/// `expecting`: the position after the bytes received, none while sending.
fn unexpected_position(msg: &ZclMessage, expecting: Option<usize>) -> String {
    let data = js::stringify(&Json::Object(msg.data.clone()));
    let expecting = expecting.map_or("undefined".into(), |p| p.to_string());
    format!("Unexpected IR code position: {data}, expecting: {expecting}.")
}

/// `learned_ir_code` and `learned_ir_timings` of the code received.
fn learned_code(msg: &ZclMessage, meta: &Meta) -> Option<Payload> {
    let seq = seq(msg).ok()?;
    let code = with_state(msg, meta, |s| match s.message(seq) {
        Ok(Some(MessageData::Receiving { length, received })) => {
            // herdsman's buffer has the announced length from the start
            let mut code = received.clone();
            code.resize(*length, 0);
            Some(code)
        }
        _ => None,
    })?;
    let mut state = Payload::new();
    state.set("learned_ir_code", buffer::base64(&code));
    state.set(
        "learned_ir_timings",
        json!({
            "modulation": 38000,
            "timings": message::timings(&code),
            "timestamp": model::util::now_ms(),
        }),
    );
    Some(state)
}

fn on_learned(msg: &ZclMessage, meta: &Meta) -> Result<Vec<Action>> {
    let seq = seq(msg)?;
    let learned = with_state(msg, meta, |s| {
        match s.message(seq)? {
            None => return Ok(false),
            Some(MessageData::Receiving { .. }) => {}
            Some(MessageData::Sending(_)) => bail!("The device ends an IR code it is receiving"),
        }
        s.clear_message(seq)?;
        Ok(true)
    })?;
    if !learned {
        return Ok(vec![]);
    }
    let key = format!("zosung_learned_{}", msg.endpoint);
    let cleared = Payload::from_iter([("learned_ir_timings".to_string(), json!(""))]);
    Ok(vec![
        study(Some(msg.endpoint), true).into(),
        // the timings are an event for Home Assistant
        Action::CancelTimers { key: key.clone() },
        Action::Timer {
            key,
            ms: 500,
            action: Box::new(Action::PublishState(cleared)),
        },
    ])
}
