//! The FP400's frames herdsman can't parse: manufacturer specific global commands 0x8A
//! (attribute values) and 0x8B (positions).

use serde_json::{Value as Json, json};

use super::super::MANUFACTURER_CODE;
use super::{ILLUMINANCE, LOCATION, OCCUPANCY, RADAR};
use crate::{Payload, PayloadExt, ZclMessage};
use protocol::zcl::{Reader, dt};

/// `fp400ParseFrame`: the payload of the sensor's command `command` (a global, manufacturer
/// specific frame from server to client).
fn payload_of(msg: &ZclMessage, command: u8) -> Option<&[u8]> {
    let [control, low, high, _, id, payload @ ..] = msg.frame()? else {
        return None;
    };
    let from_sensor = control & 0x03 == 0
        && control & 0x0c == 0x0c
        && u16::from_le_bytes([*low, *high]) == MANUFACTURER_CODE;
    (from_sensor && *id == command).then_some(payload)
}

/// `fp400TypeSizes`: the size of the types in the sensor's frames.
fn size(data_type: u8) -> Option<usize> {
    match data_type {
        dt::BOOL | dt::BITMAP8 | dt::UINT8 | dt::INT8 | dt::ENUM8 => Some(1),
        dt::UINT16 | dt::INT16 => Some(2),
        _ => None,
    }
}

/// `fp400ReadValue`
fn value(bytes: &[u8], data_type: u8) -> Option<i64> {
    Some(match (data_type, bytes) {
        (dt::UINT16, [a, b, ..]) => u16::from_le_bytes([*a, *b]).into(),
        (dt::INT16, [a, b, ..]) => i16::from_le_bytes([*a, *b]).into(),
        (dt::INT8, [a, ..]) => i8::from_le_bytes([*a]).into(),
        (_, [a, ..]) => (*a).into(),
        _ => return None,
    })
}

/// `fp400SyncAttributes`: the attribute a cluster's 0x8A frames have, with its type and name.
const SYNCED: [(&str, u16, u8, &str); 4] = [
    (OCCUPANCY, 0, dt::BITMAP8, "occupancy"),
    (ILLUMINANCE, 0, dt::UINT16, "measuredValue"),
    (RADAR, 2, dt::UINT16, "humanCount"),
    (LOCATION, 7, dt::ENUM8, "activityState"),
];

/// The clusters with 0x8A frames.
pub(super) fn synced_clusters() -> impl Iterator<Item = &'static str> {
    SYNCED.iter().map(|(cluster, ..)| *cluster)
}

/// `fp400DecodeAttributeSync`: the values of a 0x8A frame, if it has only complete records of
/// the known attribute.
pub(super) fn attribute_sync(msg: &ZclMessage) -> Option<Payload> {
    let mut rest = payload_of(msg, 0x8a).filter(|p| !p.is_empty())?;
    let (_, id, data_type, name) = *(SYNCED.iter()).find(|(c, ..)| *c == msg.cluster)?;
    let mut values = Payload::new();
    while !rest.is_empty() {
        let [low, high, kind, data @ ..] = rest else {
            return None;
        };
        let size = size(data_type)?;
        if u16::from_le_bytes([*low, *high]) != id || *kind != data_type || data.len() < size {
            return None;
        }
        values.set(name, json!(value(data, data_type)?));
        rest = &data[size..];
    }
    Some(values)
}

/// `fp400DecodeTargets`: the targets of a position event (0x8B, event 0), each a structure with
/// its id, x, y and, as the ninth field, its zone. A coordinator may deliver only the start of
/// the frame: a target whose position is missing is left out.
pub(super) fn targets(msg: &ZclMessage) -> Option<Vec<Json>> {
    let mut r = Reader::new(payload_of(msg, 0x8b)?);
    let (event, kind, count) = (r.u16()?, r.u8()?, r.u16()?);
    if event != 0 || kind != dt::STRUCT {
        return None;
    }
    let mut targets = vec![];
    for _ in 0..count {
        let Some(fields) = r.u16().map(usize::from) else {
            break;
        };
        let mut values = vec![];
        while values.len() < fields && r.remaining() > 0 {
            let data_type = r.u8()?;
            let Some(bytes) = r.take(size(data_type)?) else {
                break;
            };
            values.push(value(bytes, data_type)?);
        }
        if let [id, x, y, ..] = values[..] {
            let mut target = json!({"id": id, "x": x, "y": y});
            if let Some(zone) = values.get(8) {
                target["zone"] = json!(zone);
            }
            targets.push(target);
        }
        if values.len() < fields {
            break;
        }
    }
    Some(targets)
}
