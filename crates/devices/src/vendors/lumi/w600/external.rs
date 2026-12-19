//! `w600ExternalTempSensor()`: the W600 regulates by the temperature of a virtual sensor that
//! zigbee2mqtt sends it.
//!
//! The sensor is bound (an "activation"), then a temperature is sent as it is set, and again
//! when the thermostat asks for it while it is fresh. Everything sent goes through one queue.

use std::sync::Arc;

use anyhow::{Result, bail, ensure};
use serde_json::{Value as Json, json};

use super::super::helpers::{FICTIVE_SENSOR, lumi_read, set_meta, write_frame};
use super::{LUMI, attr, attribute, bytes, finite_number, safe_read, write_lumi};
use crate::converters::fz;
use crate::exposes::{Expose, access};
use crate::utils::date_now;
use crate::{
    Action, ContinuationCx, ConvertTarget, DeviceEvent, EventHook, Extend, Meta, Payload,
    PayloadExt, REPORT, ReadThen, RespondImpl, Responder, SetMeta, SetResult, ToZigbee, ZclMessage,
    number_json,
};
use protocol::js;

/// How long a temperature may be sent
const FRESHNESS_MS: u64 = 60_000;
const QUEUE: &str = "w600_external_sensor";
const INPUT: &str = "external_temperature_input";
const COUNTER: &str = "w600SensorBindingCounter";

/// `W600_EXTERNAL_SENSOR_CHANNELS`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Channel {
    Temperature,
    Availability,
}

impl Channel {
    const ALL: [Self; 2] = [Self::Temperature, Self::Availability];

    fn slot(self) -> u8 {
        match self {
            Self::Temperature => 0x14,
            Self::Availability => 0x17,
        }
    }

    fn marker(self) -> [u8; 4] {
        match self {
            Self::Temperature => [0x00, 0x01, 0x00, 0x55],
            Self::Availability => [0x08, 0x00, 0x07, 0xfd],
        }
    }

    fn descriptor(self) -> [u8; 22] {
        match self {
            Self::Temperature => [
                0x15, 0x0a, 0x01, 0x00, 0x00, 0x01, 0x06, 0xe6, 0xb8, 0xa9, 0xe5, 0xba, 0xa6, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x01, 0x01, 0x07, 0x65,
            ],
            Self::Availability => [
                0x15, 0x0a, 0x01, 0x09, 0xe8, 0xae, 0xbe, 0xe5, 0xa4, 0x87, 0xe5, 0x9c, 0xa8, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x01, 0x01, 0x03, 0x65,
            ],
        }
    }
}

/// A temperature to send, in hundredths of a degree.
#[derive(Clone, Copy, Debug)]
struct Sample {
    value: f64,
    received_at: u64,
}

impl Sample {
    fn fresh(self) -> bool {
        (date_now().checked_sub(self.received_at)).is_some_and(|age| age <= FRESHNESS_MS)
    }
}

/// The virtual sensor is bound.
struct Activation {
    id: u64,
    availability_sent: bool,
    sample: Option<Sample>,
    /// The requests answered: the transaction sequence number (repeated frames have the same)
    /// with the frame, and when
    requests: Vec<((u8, Vec<u8>), u64)>,
}

#[derive(Default)]
struct Sensor {
    /// Commands queued before the sensor was selected again do nothing
    generation: u64,
    last_activation: u64,
    activation: Option<Activation>,
}

impl Sensor {
    const STORE: &str = "w600ExternalSensor";

    fn with<R>(meta: &Meta, f: impl FnOnce(&mut Self) -> R) -> R {
        (meta.store).with(meta.device.ieee_addr, Self::STORE, f)
    }

    fn clear(&mut self) {
        self.generation += 1;
        self.activation = None;
    }

    /// The activation `id`, unless another one came after it.
    fn activation(&mut self, id: u64) -> Option<&mut Activation> {
        self.activation.as_mut().filter(|a| a.id == id)
    }
}

/// `writeW600ExternalSensorPayload`: a frame with the next counter (`device.meta`).
fn send(action: u8, body: Vec<u8>) -> Action {
    Action::computed(move |cx| {
        let stored = cx.meta.device.meta.get(COUNTER).and_then(Json::as_u64);
        let counter = stored.and_then(|c| u8::try_from(c).ok()).unwrap_or(0x12);
        vec![
            set_meta(COUNTER, json!(counter.wrapping_add(1))),
            write_frame(0x44, counter, action, &body),
        ]
    })
}

/// `writeW600ExternalSensorBinding`
fn bind(meta: &Meta, unbind: bool) -> [Action; 2] {
    let seconds = u32::try_from(date_now() / 1000).unwrap_or(u32::MAX);
    Channel::ALL.map(|channel| {
        let mut body = seconds.to_be_bytes().to_vec();
        body.push(channel.slot());
        body.extend(meta.device.ieee_addr.0.to_be_bytes());
        if unbind {
            body.extend([0; 12]);
        } else {
            body.extend(FICTIVE_SENSOR);
            body.extend(channel.marker());
            body.extend(channel.descriptor());
        }
        send(if unbind { 4 } else { 2 }, body)
    })
}

/// `writeW600ExternalSensorSample`
#[expect(
    clippy::cast_possible_truncation,
    reason = "`writeFloatBE` writes the nearest single"
)]
fn send_sample(channel: Channel, value: f64) -> Action {
    let mut body = FICTIVE_SENSOR.to_vec();
    body.extend(channel.marker());
    body.extend(match channel {
        Channel::Temperature => (value as f32).to_be_bytes(),
        Channel::Availability => 1_u32.to_be_bytes(),
    });
    send(5, body)
}

/// `parseW600SensorSelection`: whether the external sensor is selected.
fn selection(value: &Json, key: &str) -> Result<bool> {
    match selected(value) {
        Some(external) => Ok(external),
        None => bail!("{key} must be one of: internal, external"),
    }
}

/// `getW600SensorSelectionFromState`
fn selected(value: &Json) -> Option<bool> {
    match value.as_str()?.trim().to_lowercase().as_str() {
        "external" => Some(true),
        "internal" => Some(false),
        _ => None,
    }
}

/// `parseW600ExternalTemperatureInput`
fn temperature(value: &Json) -> Result<f64> {
    let given = match value {
        Json::Number(_) => true,
        Json::String(s) => !s.trim().is_empty(),
        _ => false,
    };
    ensure!(given, "{INPUT} must be a number");
    let number = finite_number(value, INPUT)?;
    if !(-40.0..=125.0).contains(&number) {
        bail!("{INPUT} must be between -40 and 125");
    }
    Ok(js::math_round(number * 100.0))
}

/// A `/set` of the sensor, the temperature or both.
#[derive(Clone, Copy)]
struct Command {
    /// The sensor the command selects: whether it is the external one
    requested: Option<bool>,
    /// Whether the external sensor was selected before
    external: bool,
    /// The key zigbee2mqtt gave the converter
    selects: bool,
    sample: Option<Sample>,
    generation: u64,
}

impl Command {
    fn assert_fresh(self) -> Result<()> {
        ensure!(
            self.sample.is_none_or(Sample::fresh),
            "W600 external temperature sample expired while waiting to send; provide a fresh sample"
        );
        Ok(())
    }

    /// The command when its turn came.
    fn run(self, cx: &ContinuationCx) -> Result<SetResult> {
        let meta = cx.meta;
        let (generation, active) = Sensor::with(meta, |s| {
            (s.generation, s.activation.as_ref().map(|a| a.id))
        });
        if generation != self.generation {
            return Ok(SetResult::default());
        }
        self.assert_fresh()?;
        let mut result = SetResult::default();
        if self.requested == Some(false) {
            result.actions.push(write_lumi(attr::SENSOR_SOURCE, 0));
            result.actions.extend(bind(meta, true));
            result.state.set("sensor", "internal");
            return Ok(result);
        }
        let activation = match active {
            Some(id) if !self.selects && self.external && self.requested != Some(true) => id,
            _ => {
                let (id, arm) = arm(meta);
                result.actions.push(arm);
                result.state.set("sensor", "external");
                id
            }
        };
        if let Some(sample) = self.sample {
            let then = ReadThen::with_cx(None, move |_| self.send_sample(sample, activation));
            result.actions.push(then.into());
            result.state.set(INPUT, number_json(sample.value / 100.0));
        }
        Ok(result)
    }

    fn send_sample(self, sample: Sample, activation: u64) -> Result<SetResult> {
        self.assert_fresh()?;
        let sent = Action::computed(move |cx| {
            let announce = Sensor::with(cx.meta, |s| {
                let a = s.activation(activation)?;
                a.sample = Some(sample);
                (!a.availability_sent && sample.fresh()).then_some(())
            });
            if announce.is_none() {
                return vec![];
            }
            let sent = Action::computed(move |cx| {
                Sensor::with(cx.meta, |s| {
                    if let Some(a) = s.activation(activation) {
                        a.availability_sent = true;
                    }
                });
                vec![]
            });
            vec![send_sample(Channel::Availability, sample.value), sent]
        });
        Ok(SetResult {
            actions: vec![send_sample(Channel::Temperature, sample.value), sent],
            state: Payload::new(),
        })
    }
}

/// Binds the virtual sensor and selects it.
fn arm(meta: &Meta) -> (u64, Action) {
    let id = Sensor::with(meta, |s| {
        s.last_activation += 1;
        s.activation = Some(Activation {
            id: s.last_activation,
            availability_sent: false,
            sample: None,
            requests: vec![],
        });
        s.last_activation
    });
    let mut actions = bind(meta, false).to_vec();
    actions.push(write_lumi(attr::SENSOR_SOURCE, 1));
    let disarm = Action::computed(move |cx| {
        Sensor::with(cx.meta, |s| {
            if s.activation(id).is_some() {
                s.clear();
            }
        });
        vec![]
    });
    let arm = Action::Try {
        actions,
        fallback: vec![disarm, Action::rethrow()],
    };
    (id, arm)
}

fn assert_first_endpoint(set: &SetMeta) -> Result<()> {
    set.assert_endpoint()?;
    let first = matches!(set.target, ConvertTarget::Endpoint(None | Some(1)));
    ensure!(
        first,
        "W600 external temperature is only supported on endpoint 1"
    );
    Ok(())
}

/// One converter for both keys, so that a command with both is executed once.
fn set(key: &str, value: &Json, set: &SetMeta) -> Result<SetResult> {
    assert_first_endpoint(set)?;
    let given = |name: &str| {
        let given = if name == key {
            Some(value)
        } else {
            set.message.get(name)
        };
        given.filter(|v| !v.is_null())
    };
    let requested = given("sensor")
        .map(|v| selection(v, "sensor"))
        .transpose()?;
    let value = given(INPUT).map(temperature).transpose()?;
    let current = set.meta.state.get("sensor").and_then(selected);
    if value.is_some() && requested.or(current) != Some(true) {
        bail!("{INPUT} can only be used when sensor is external");
    }
    let received_at = date_now();
    let generation = Sensor::with(&set.meta, |s| {
        if requested.is_some() {
            s.clear();
        }
        s.generation
    });
    let command = Command {
        requested,
        external: current == Some(true),
        selects: key == "sensor",
        sample: value.map(|value| Sample { value, received_at }),
        generation,
    };
    let run = ReadThen::with_cx(None, move |cx| command.run(cx));
    Ok(SetResult {
        actions: vec![Action::Serialized {
            key: QUEUE.into(),
            actions: vec![run.into()],
        }],
        state: Payload::new(),
    })
}

/// `getW600ExternalSensorRequestChannel`: what the thermostat asks the virtual sensor for.
fn requested_channel(data: &[u8]) -> Option<Channel> {
    let [0xaa, 0x71, 15, 0x84, _, _, 6, 0x41, 12 | 15, rest @ ..] = data else {
        return None;
    };
    let sum = data[..6].iter().fold(0_u8, |sum, b| sum.wrapping_add(*b));
    let marker = rest.strip_prefix(&FICTIVE_SENSOR)?;
    (Channel::ALL.into_iter()).find(|channel| sum == 0 && channel.marker() == marker)
}

/// Answers a request of the thermostat with the temperature last set.
fn answer(msg: &ZclMessage, meta: &Meta) -> Vec<Action> {
    let request = (msg.endpoint == 1).then(|| bytes(msg, attr::SENSOR_BINDING));
    let Some(data) = request.flatten() else {
        return vec![];
    };
    let Some(channel) = requested_channel(&data) else {
        return vec![];
    };
    let identity = (msg.tsn, data);
    let now = date_now();
    let activation = Sensor::with(meta, |s| {
        let a = s.activation.as_mut()?;
        a.requests
            .retain(|(_, at)| now.saturating_sub(*at) <= FRESHNESS_MS);
        if a.requests.iter().any(|(i, _)| *i == identity) {
            return None;
        }
        a.requests.push((identity.clone(), now));
        if a.requests.len() > 256 {
            a.requests.remove(0);
        }
        Some(a.id)
    });
    let Some(activation) = activation else {
        return vec![];
    };
    let forget = move |s: &mut Sensor| {
        if let Some(a) = s.activation(activation) {
            a.requests.retain(|(i, _)| *i != identity);
        }
    };
    let send = Action::computed(move |cx| {
        let sample = Sensor::with(cx.meta, |s| {
            let sample = s.activation(activation)?.sample.filter(|s| s.fresh());
            if sample.is_none() {
                forget(s);
            }
            sample
        });
        let Some(sample) = sample else {
            return vec![];
        };
        let forget = forget.clone();
        let failed = Action::computed(move |cx| {
            Sensor::with(cx.meta, &forget);
            vec![]
        });
        vec![Action::Try {
            actions: vec![send_sample(channel, sample.value).with_default_endpoint(1)],
            fallback: vec![failed, Action::rethrow()],
        }]
    });
    vec![Action::Serialized {
        key: QUEUE.into(),
        actions: vec![send],
    }]
}

fn convert(msg: &ZclMessage, meta: &Meta) -> Option<Payload> {
    if msg.endpoint != 1 {
        return None;
    }
    let number = |id: u16| attribute(msg, id).and_then(Json::as_f64);
    let mut p = Payload::new();
    match number(attr::SENSOR_SOURCE) {
        Some(1.0) => p.set("sensor", "external"),
        Some(0.0) => {
            p.set("sensor", "internal");
            Sensor::with(meta, Sensor::clear);
        }
        _ => {}
    }
    if let Some(status) = number(attr::EXTERNAL_SENSOR_STATUS) {
        p.set("external_temperature_problem", status == 2.0);
    }
    (!p.is_empty()).then_some(p)
}

fn exposes() -> Vec<Expose> {
    vec![
        Expose::enumeration(
            "sensor",
            access::ALL,
            vec![json!("internal"), json!("external")],
        )
        .with_label("Temperature source")
        .with_description(
            "Choose whether the thermostat uses its internal sensor or data provided via \
             'External Sensor Temperature'",
        )
        .with_category("config"),
        Expose::numeric(INPUT, access::ALL)
            .with_unit("°C")
            .with_value_min(json!(-40))
            .with_value_max(json!(125))
            .with_value_step(json!(0.01))
            .with_description(
                "Manual external temperature forwarded to the W600 when temperature source is \
                 external",
            )
            .with_category("config"),
        Expose::binary(
            "external_temperature_problem",
            access::STATE_GET,
            true.into(),
            false.into(),
        )
        .with_description(
            "Thermostat fell back to its internal sensor after 75 minutes without a fresh \
             external temperature",
        )
        .with_category("diagnostic")
        .with_homeassistant(json!({
            "deviceClass": "problem",
            "name": "External temperature status",
        })),
    ]
}

pub fn external_temp_sensor() -> Extend {
    let forget = EventHook {
        // herdsman: an interview that started, which comes before any other interview status
        events: vec![
            DeviceEvent::Announce,
            DeviceEvent::Joined,
            DeviceEvent::Interview,
        ],
        actions: vec![Action::computed(|cx| {
            Sensor::with(cx.meta, Sensor::clear);
            vec![]
        })],
        ..Default::default()
    };
    Extend {
        exposes: exposes(),
        from_zigbee: vec![fz(LUMI, REPORT, vec![], Arc::new(convert))],
        to_zigbee: vec![
            ToZigbee::new(["sensor", INPUT])
                .on_set(set)
                .on_get(|_, set| {
                    assert_first_endpoint(set)?;
                    Ok(vec![lumi_read(attr::SENSOR_SOURCE)])
                }),
            ToZigbee::new(["external_temperature_problem"])
                .get_actions(vec![lumi_read(attr::EXTERNAL_SENSOR_STATUS)]),
        ],
        responders: vec![Responder {
            cluster: LUMI.into(),
            types: REPORT.to_vec(),
            respond: RespondImpl::Native(Arc::new(answer)),
        }],
        configure: vec![safe_read(&[
            attr::SENSOR_SOURCE,
            attr::EXTERNAL_SENSOR_STATUS,
        ])],
        on_event: vec![forget],
        ..Default::default()
    }
}
