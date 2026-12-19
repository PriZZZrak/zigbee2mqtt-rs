//! `w600Heartbeat()`: battery, alarms and the firmware version in attribute 0x00F7.

use std::sync::Arc;

use serde_json::json;

use super::super::attributes::decode_firmware_version;
use super::{LUMI, attr, bytes};
use crate::converters::fz;
use crate::exposes::{Expose, access, presets};
use crate::{
    Action, DeviceField, Extend, Meta, Payload, PayloadExt, REPORT, RespondImpl, Responder,
    ZclMessage,
};
use protocol::zcl::dt;

/// A value of the heartbeat.
enum Value<'a> {
    Number(i64),
    Bytes(&'a [u8]),
}

/// `decodeW600Heartbeat`: `[key, type, value]...` up to the first unknown type or cut value.
fn decode(mut data: &[u8]) -> Vec<(u8, Value<'_>)> {
    let mut values = vec![];
    while let [key, kind, rest @ ..] = data {
        let (value, length) = match (*kind, rest) {
            (dt::BOOL | dt::UINT8 | dt::ENUM8, [v, ..]) => (Value::Number((*v).into()), 1),
            (dt::INT8, [v, ..]) => (Value::Number(v.cast_signed().into()), 1),
            (dt::UINT16 | dt::ENUM16, [a, b, ..]) => {
                (Value::Number(u16::from_le_bytes([*a, *b]).into()), 2)
            }
            (dt::INT16, [a, b, ..]) => (Value::Number(i16::from_le_bytes([*a, *b]).into()), 2),
            (dt::UINT32, [a, b, c, d, ..]) => {
                let value = u32::from_le_bytes([*a, *b, *c, *d]);
                (Value::Number(value.into()), 4)
            }
            (dt::OCTET_STR, [length, rest @ ..]) => {
                let length = usize::from(*length);
                let Some(value) = rest.get(..length) else {
                    break;
                };
                (Value::Bytes(value), 1 + length)
            }
            _ => break,
        };
        values.push((*key, value));
        data = &rest[length..];
    }
    values
}

fn convert(msg: &ZclMessage, _: &Meta) -> Option<Payload> {
    let data = bytes(msg, attr::HEARTBEAT)?;
    let mut p = Payload::new();
    for (key, value) in decode(&data) {
        match (key, value) {
            (0x18, Value::Number(v)) => p.set("battery", v.clamp(0, 100)),
            (0x17, Value::Number(v)) if v > 0 => p.set("voltage", v),
            // `decodeW600Heartbeat9c`
            (0x9c, Value::Bytes(v)) if v.len() >= 8 => {
                let (alarm, open) = match v[4] {
                    0x00 => (Some(false), Some(false)),
                    0x0d | 0x0e => (Some(false), Some(true)),
                    0x10 => (Some(true), None),
                    _ => (None, None),
                };
                if let Some(alarm) = alarm {
                    p.set("valve_alarm", alarm);
                }
                if let Some(open) = open {
                    p.set("window_open", open);
                }
            }
            _ => {}
        }
    }
    (!p.is_empty()).then_some(p)
}

/// `device.softwareBuildID` from key 0x0D.
fn firmware(msg: &ZclMessage, _: &Meta) -> Vec<Action> {
    let Some(data) = bytes(msg, attr::HEARTBEAT) else {
        return vec![];
    };
    let version = decode(&data).into_iter().rev().find_map(|(key, value)| {
        let Value::Number(v) = value else { return None };
        let v = u32::try_from(v).ok().filter(|_| key == 0x0d)?;
        decode_firmware_version(v.into())
    });
    (version.into_iter())
        .map(|v| Action::set_device_field(DeviceField::SwBuildId, v))
        .collect()
}

pub fn heartbeat() -> Extend {
    Extend {
        exposes: vec![
            presets::battery().with_description("Battery percentage"),
            presets::battery_voltage().with_homeassistant(json!({"icon": "mdi:current-dc"})),
            Expose::binary("valve_alarm", access::STATE, true.into(), false.into())
                .with_category("diagnostic")
                .with_description(
                    "Indicates whether temperature control abnormal notification has reported an \
                     active alert",
                ),
            Expose::binary("window_open", access::STATE, true.into(), false.into())
                .with_description(
                    "Indicates whether open window detection has reported an open window",
                ),
        ],
        from_zigbee: vec![fz(LUMI, REPORT, vec![], Arc::new(convert))],
        responders: vec![Responder {
            cluster: LUMI.into(),
            types: REPORT.to_vec(),
            respond: RespondImpl::Native(Arc::new(firmware)),
        }],
        ..Default::default()
    }
}
