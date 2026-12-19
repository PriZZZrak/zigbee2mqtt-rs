//! `lumiExternalSensor()`: the W100 shows the values of a virtual sensor zigbee2mqtt sends it.

use std::sync::Arc;

use serde_json::{Value as Json, json};

use super::super::helpers::{FICTIVE_SENSOR, lumi_read};
use super::frames::send_frame;
use super::{Kept, STORE};
use crate::converters::fz;
use crate::exposes::{Expose, access};
use crate::utils::{date_now, get_from_lookup, to_number};
use crate::{Action, Extend, Fields, FromZigbee, Payload, REPORT, SetMeta, SetResult, ToZigbee};
use protocol::js;
use protocol::types::Ieee;

const TEMPERATURE: &str = "external_temperature";
const HUMIDITY: &str = "external_humidity";

/// `w100WriteExternal`: when the W100 sleeps the write fails, then the last value of each is
/// sent when it wakes up ([`super::events`]).
#[expect(
    clippy::cast_possible_truncation,
    reason = "`writeFloatBE` writes the nearest single"
)]
pub(super) fn write_external(key: &'static str, value: f64) -> Action {
    let mut payload = FICTIVE_SENSOR.to_vec();
    let resource = if key == TEMPERATURE { 0x01 } else { 0x02 };
    payload.extend([0x00, resource, 0x00, 0x55]);
    payload.extend((js::math_round(value * 100.0) as f32).to_be_bytes());
    let keep = move |value: Option<f64>| {
        Action::for_device(move |device, store, _| {
            store.with(device.ieee_addr, STORE, |k: &mut Kept| {
                k.pending_external.retain(|(pending, _)| *pending != key);
                k.pending_external.extend(value.map(|v| (key, v)));
            });
            vec![]
        })
    };
    Action::Try {
        actions: vec![send_frame(0x05, payload), keep(None)],
        fallback: vec![keep(Some(value))],
    }
}

/// The frames that register the virtual sensor's humidity and temperature, or remove them.
fn select_sensor(ieee: Ieee, external: bool) -> [Action; 2] {
    const HUMIDITY_SENSOR: [u8; 26] = [
        0x00, 0x02, 0x00, 0x55, 0x15, 0x0a, 0x01, 0x00, 0x00, 0x01, 0x06, 0xe6, 0xb9, 0xbf, 0xe5,
        0xba, 0xa6, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x08, 0x65,
    ];
    const TEMPERATURE_SENSOR: [u8; 26] = [
        0x00, 0x01, 0x00, 0x55, 0x15, 0x0a, 0x01, 0x00, 0x00, 0x01, 0x06, 0xe6, 0xb8, 0xa9, 0xe5,
        0xba, 0xa6, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x07, 0x63,
    ];
    let seconds = u32::try_from(date_now() / 1000).unwrap_or(u32::MAX);
    [(0x15, HUMIDITY_SENSOR), (0x14, TEMPERATURE_SENSOR)].map(|(kind, sensor)| {
        let mut payload = seconds.to_be_bytes().to_vec();
        payload.push(kind);
        payload.extend(ieee.0.to_be_bytes());
        if external {
            payload.extend(FICTIVE_SENSOR);
            payload.extend(sensor);
        } else {
            payload.extend([0x00; 12]);
        }
        send_frame(if external { 0x02 } else { 0x04 }, payload)
    })
}

fn set(key: &str, value: &Json, set: &SetMeta) -> anyhow::Result<SetResult> {
    if key == "sensor" {
        set.assert_endpoint()?;
        let mut actions = vec![];
        if let Some(external) = match value.as_str() {
            Some("external") => Some(true),
            Some("internal") => Some(false),
            _ => None,
        } {
            actions.extend(select_sensor(set.meta.device.ieee_addr, external));
        }
        actions.push(lumi_read(0x0172));
        return Ok(SetResult {
            actions,
            state: Payload::new(),
        });
    }
    if set.meta.state.get_str("sensor") != Some("external") {
        return Ok(SetResult::default());
    }
    let key = if key == TEMPERATURE {
        TEMPERATURE
    } else {
        HUMIDITY
    };
    Ok(SetResult {
        actions: vec![write_external(key, to_number(value, Some(key))?)],
        state: Payload::from_iter([(key.to_string(), value.clone())]),
    })
}

fn from_zigbee() -> FromZigbee {
    const SENSORS: [(&str, &str); 4] = [
        ("0", "internal"),
        ("1", "internal"),
        ("2", "external"),
        ("3", "external"),
    ];
    fz(
        "manuSpecificLumi",
        REPORT,
        vec![],
        Arc::new(|msg, meta| {
            let sensor = match get_from_lookup(msg.data.get("370")?, &SENSORS) {
                Ok(sensor) => *sensor,
                Err(e) => {
                    tracing::error!("{}: {} conversion failed: {e:#}", meta.model, msg.cluster);
                    return None;
                }
            };
            Some(Payload::from_iter([("sensor".into(), json!(sensor))]))
        }),
    )
}

pub fn external_sensor() -> Extend {
    let value = |name: &str, unit: &str, min: i64, description: &str| {
        Expose::numeric(name, access::STATE_SET)
            .with_unit(unit)
            .with_value_min(json!(min))
            .with_value_max(json!(100))
            .with_description(description)
            .with_category("config")
    };
    Extend {
        exposes: vec![
            Expose::enumeration(
                "sensor",
                access::ALL,
                vec![json!("internal"), json!("external")],
            )
            .with_description("Select mode to display sensor: internal or both with external")
            .with_category("config"),
            value(
                TEMPERATURE,
                "°C",
                -100,
                "Value for external temperature sensor",
            )
            .with_value_step(json!(0.1)),
            value(HUMIDITY, "%", 0, "Value for external humidity sensor"),
        ],
        from_zigbee: vec![from_zigbee()],
        to_zigbee: vec![
            ToZigbee::new(["sensor", TEMPERATURE, HUMIDITY])
                .on_set(set)
                .on_get(|_, _| Ok(vec![lumi_read(0x0172)])),
        ],
        ..Default::default()
    }
}
