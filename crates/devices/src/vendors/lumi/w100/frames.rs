//! What is sent to the W100: PMTSD frames in attribute 0xFFF2, and 0x0174.

use anyhow::Result;
use serde_json::{Value as Json, json};

use super::super::helpers::{lumi_write, set_meta, write_frame};
use super::{
    FAN_VALUES, Kept, MODE_VALUES, STORE, allowed_fan_modes, allowed_modes, known_state,
    number_json, setpoint_range, setpoint_step,
};
use crate::utils::get_from_lookup;
use crate::{Action, Fields, Meta, Payload, PayloadExt};
use protocol::js;
use protocol::types::Ieee;
use protocol::zcl::dt;

pub(super) const HUB_MAC: [u8; 6] = [0x54, 0xef, 0x44, 0x80, 0x71, 0x1a];
pub(super) const PMTSD_MARKER: [u8; 4] = [0x08, 0x00, 0x08, 0x44];

const PMTSD_MODES: [&str; 3] = ["cool", "heat", "auto"];
const PMTSD_FAN_MODES: [&str; 4] = ["auto", "low", "medium", "high"];

/// `w100WriteFrame(entity, 0x44, w100NextCounter(device), action, payload)`: the W100 expects
/// an incrementing frame counter. It continues after a restart, skipping the values that may
/// have been sent after the last save.
pub(super) fn send_frame(action: u8, payload: Vec<u8>) -> Action {
    Action::computed(move |cx| {
        let device = cx.meta.device;
        let loaded = (cx.meta.store).with(device.ieee_addr, STORE, |k: &mut Kept| {
            std::mem::replace(&mut k.counter_loaded, true)
        });
        let last = device.meta.get("w100Counter").map_or(0.0, js::number);
        let skip = if loaded { 0.0 } else { 10.0 };
        let counter = js::to_uint8(last + 1.0 + skip);
        vec![
            set_meta("w100Counter", json!(counter)),
            write_frame(0x44, counter, action, &payload),
        ]
    })
}

/// The values of PMTSD: power, mode, target, fan speed, unused.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Pmtsd(pub(super) [f64; 5]);

const KEYS: [&str; 5] = ["p", "m", "t", "s", "d"];

impl Pmtsd {
    pub(super) const P: usize = 0;
    pub(super) const M: usize = 1;
    pub(super) const T: usize = 2;
    pub(super) const S: usize = 3;
    pub(super) const D: usize = 4;

    /// `w100GetPmtsd`: the last values sent to or received from the W100, else the state's.
    /// Every frame contains all values, building it from the state would resend stale values
    /// when two commands arrive before the state is updated.
    pub(super) fn current(meta: &Meta) -> Self {
        if let Some(Json::Object(stored)) = meta.device.meta.get("w100Pmtsd") {
            return Self(KEYS.map(|k| stored.get(k).map_or(f64::NAN, js::number)));
        }
        let state = known_state(meta.state);
        let number = |key: &str| state.get(key).map_or(f64::NAN, js::number);
        let mode = state.get_str("system_mode");
        Self([
            if mode == Some("off") { 1.0 } else { 0.0 },
            index_of(&PMTSD_MODES, mode),
            number("occupied_heating_setpoint"),
            index_of(&PMTSD_FAN_MODES, state.get_str("fan_mode")),
            number("unused"),
        ])
    }

    /// The index of a value by its letter, in any case.
    pub(super) fn index(letter: char) -> Option<usize> {
        let letter = letter.to_ascii_lowercase();
        KEYS.iter().position(|k| k.starts_with(letter))
    }

    pub(super) fn set_mode(&mut self, mode: &str) {
        self.0[Self::P] = if mode == "off" { 1.0 } else { 0.0 };
        if mode != "off" {
            self.0[Self::M] = index_of(&PMTSD_MODES, Some(mode));
        }
    }

    pub(super) fn set_fan_mode(&mut self, mode: &str) {
        self.0[Self::S] = index_of(&PMTSD_FAN_MODES, Some(mode));
    }

    /// `w100PmtsdToState`
    pub(super) fn state(&self) -> Payload {
        let [p, m, t, s, d] = self.0;
        let mode = if p == 1.0 {
            Some("off")
        } else {
            at(&PMTSD_MODES, m)
        };
        let mut state = Payload::new();
        if let Some(mode) = mode {
            state.set("system_mode", mode);
        }
        state.set("occupied_heating_setpoint", number_json(t));
        if let Some(fan_mode) = at(&PMTSD_FAN_MODES, s) {
            state.set("fan_mode", fan_mode);
        }
        state.set("unused", js::number_to_string(d));
        state
    }

    /// `w100SendPMTSD`
    pub(super) fn send(&self) -> Vec<Action> {
        let stored: Payload = (KEYS.iter().zip(self.0))
            .map(|(k, v)| ((*k).to_string(), number_json(v)))
            .collect();
        let [p, m, t, s, d] = self.0.map(js::number_to_string);
        let data = format!("P{p}_M{m}_T{t}_S{s}_D{d}");
        let mut payload = vec![0x00, 0x00];
        payload.extend(HUB_MAC);
        payload.extend(PMTSD_MARKER);
        payload.push(js::to_uint8(js::number(&json!(data.len()))));
        payload.extend(data.as_bytes());
        vec![
            set_meta("w100Pmtsd", Json::Object(stored)),
            send_frame(0x05, payload),
        ]
    }
}

/// `Math.max(0, names.indexOf(name))`
#[expect(clippy::cast_precision_loss, reason = "a handful of names")]
fn index_of(names: &[&str], name: Option<&str>) -> f64 {
    (names.iter().position(|n| Some(*n) == name)).unwrap_or(0) as f64
}

/// `names[index]`
fn at(names: &[&'static str], index: f64) -> Option<&'static str> {
    (names.iter().copied().zip(0_u8..)).find_map(|(n, i)| (f64::from(i) == index).then_some(n))
}

/// `w100Enum`
pub(super) fn tlv_enum(tag: u8, value: u8) -> Vec<u8> {
    vec![tag, dt::ENUM8, value]
}

/// `w100Temperature`
pub(super) fn tlv_temperature(tag: u8, celsius: f64) -> Vec<u8> {
    let [low, high, ..] = js::to_int32(js::math_round(celsius * 100.0)).to_le_bytes();
    vec![tag, dt::INT16, low, high]
}

/// `w100WriteThermostat`
pub(super) fn write_thermostat(tlv: &[u8]) -> Action {
    lumi_write(0x0174, dt::OCTET_STR, json!(tlv))
}

/// `w100WriteLegacyMode`: subscribes the W100 to the PMTSD thermostat or unsubscribes it.
pub(super) fn write_legacy_mode(ieee: Ieee, on: bool) -> Action {
    const SUBSCRIPTION: [u8; 26] = [
        0x08, 0x00, 0x08, 0x44, 0x15, 0x0a, 0x01, 0x09, 0xe7, 0xa9, 0xba, 0xe8, 0xb0, 0x83, 0xe5,
        0x8a, 0x9f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x01, 0x2a, 0x40,
    ];
    let mut payload = vec![0x68, 0x91, rand::random(), rand::random(), 0x18];
    payload.extend(ieee.0.to_be_bytes());
    if on {
        payload.extend([0x00, 0x00]);
        payload.extend(HUB_MAC);
        payload.extend(SUBSCRIPTION);
    } else {
        payload.extend([0x00; 12]);
    }
    send_frame(if on { 0x02 } else { 0x04 }, payload)
}

/// `w100Bitmap`: bit n is set when the (fan) mode of value n is allowed.
fn bitmap(modes: &[&str], values: &[(&str, u8)]) -> u8 {
    (values.iter().filter(|(name, _)| modes.contains(name))).fold(0, |b, (_, v)| b | (1 << v))
}

/// The thermostat a subscription describes: state, range, and the modes allowed (ignored by
/// firmware without those tags).
fn thermostat_tlv(state: &Payload, options: &Payload) -> Result<Vec<u8>> {
    let (min, max) = setpoint_range(options);
    let step = setpoint_step(options);
    let value = |key: &str| state.get(key).unwrap_or(&Json::Null);
    let setpoint = js::number(value("occupied_heating_setpoint"));
    let system_modes = bitmap(&allowed_modes(options), &MODE_VALUES);
    let fan_modes = bitmap(&allowed_fan_modes(options), &FAN_VALUES);
    Ok([
        tlv_enum(1, *get_from_lookup(value("system_mode"), &MODE_VALUES)?),
        tlv_temperature(2, js::math_round(setpoint / step) * step),
        tlv_enum(3, *get_from_lookup(value("fan_mode"), &FAN_VALUES)?),
        tlv_temperature(4, min),
        tlv_temperature(5, max),
        tlv_temperature(6, min),
        tlv_temperature(7, max),
        vec![8, dt::BITMAP8, system_modes, 9, dt::BITMAP8, fan_modes],
    ]
    .concat())
}

/// `w100Subscribe`: the W100 forgets this when it reboots.
pub(super) fn subscribe(meta: &Meta, options: &Payload) -> Vec<Action> {
    let device = meta.device;
    let mut steps = vec![];
    // a PMTSD subscription survives the firmware update, clear it once
    if !device.meta.get("w100PmtsdCleared").is_some_and(js::truthy) {
        steps.push(write_legacy_mode(device.ieee_addr, false));
        steps.push(set_meta("w100PmtsdCleared", json!(true)));
    }
    let step = js::math_round(setpoint_step(options) * 100.0);
    steps.push(lumi_write(0x0175, dt::UINT16, number_json(step)));
    steps.push(match thermostat_tlv(&known_state(meta.state), options) {
        Ok(tlv) => write_thermostat(&tlv),
        Err(e) => Action::Fail(format!("{e:#}")),
    });
    steps
}
