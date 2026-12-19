//! Aqara W100 (TH-S04D): the thermostat it shows and controls (`w100Thermostat()`,
//! `w100_specific`, `w100_pmtsd`, `w100_mode`) and its external sensor (`lumiExternalSensor()`).
//!
//! Older firmware speaks PMTSD (`P0_M1_T21_S0_D0` in frames written to attribute 0xFFF2), newer
//! firmware TLVs in attribute 0x0174 (`ha`). What herdsman keeps in `device.meta` (`w100HaMode`,
//! `w100ThermostatMode`, `w100Pmtsd`, `w100Counter`, `w100PmtsdCleared`) has the same names here.

mod events;
mod external;
mod frames;
mod receive;
mod set;

use std::sync::Arc;

use serde_json::{Value as Json, json};

use crate::exposes::{Expose, access};
use crate::{Extend, Fields, Payload, number_json, precision_round};
use model::database::DeviceRecord;
use protocol::js;

pub use external::external_sensor;
pub use receive::{fz_temperature as fz_w100_temperature, specific as w100_specific};
pub use set::{
    configure_mode as w100_configure_mode, tz_mode as tz_w100_mode, tz_pmtsd as tz_w100_pmtsd,
};

const SYSTEM_MODES: [&str; 4] = ["off", "heat", "cool", "auto"];
const FAN_MODES: [&str; 4] = ["auto", "low", "medium", "high"];

/// `w100Modes` / `w100FanModes`: the values of 0x0174.
const MODE_VALUES: [(&str, u8); 4] = [("off", 0), ("auto", 1), ("cool", 3), ("heat", 4)];
const FAN_VALUES: [(&str, u8); 4] = [("low", 1), ("medium", 2), ("high", 3), ("auto", 5)];

/// herdsman's `globalStore` values of a W100.
#[derive(Default)]
struct Kept {
    last_report: Option<u64>,
    last_restore: u64,
    struct_received: u64,
    counter_loaded: bool,
    /// The external values the sleeping device didn't get, by key.
    pending_external: Vec<(&'static str, f64)>,
}

const STORE: &str = "w100";

/// `w100EnsureDefaults`: the state the converters publish where none is known yet.
fn known_state(state: &Payload) -> Payload {
    [
        ("system_mode", json!("off")),
        ("occupied_heating_setpoint", json!(15)),
        ("fan_mode", json!("auto")),
        ("unused", json!("0")),
        ("thermostat_mode", json!("OFF")),
    ]
    .into_iter()
    .map(|(key, default)| {
        let known = state.get(key).filter(|v| !v.is_null());
        (key.to_string(), known.cloned().unwrap_or(default))
    })
    .collect()
}

fn number_option(options: &Payload, key: &str) -> Option<f64> {
    (options.get(key).filter(|v| !v.is_null())).map(js::number)
}

/// `w100SetpointRange`
fn setpoint_range(options: &Payload) -> (f64, f64) {
    (
        number_option(options, "min_target_temp").unwrap_or(5.0),
        number_option(options, "max_target_temp").unwrap_or(30.0),
    )
}

/// `w100SetpointStep`
fn setpoint_step(options: &Payload) -> f64 {
    let step = options
        .get("setpoint_step")
        .map_or(f64::NAN, |v| precision_round(js::number(v), 1));
    if (0.1..=1.0).contains(&step) {
        step
    } else {
        0.5
    }
}

/// The names of `all` in the list option `key`, `None` when it isn't a list.
fn selected(options: &Payload, key: &str, all: [&'static str; 4]) -> Option<Vec<&'static str>> {
    let selected = options.get(key)?.as_array()?;
    let chosen = |name: &&str| selected.iter().any(|v| v == *name);
    Some(all.into_iter().filter(chosen).collect())
}

/// `w100AllowedModes`
fn allowed_modes(options: &Payload) -> Vec<&'static str> {
    selected(options, "system_modes", SYSTEM_MODES)
        .filter(|modes| !modes.is_empty())
        .unwrap_or_else(|| SYSTEM_MODES.to_vec())
}

/// `w100AllowedFanModes`: none with `none`.
fn allowed_fan_modes(options: &Payload) -> Vec<&'static str> {
    let Some(modes) = selected(options, "fan_modes", FAN_MODES) else {
        return FAN_MODES.to_vec();
    };
    let none = (options.get("fan_modes").and_then(Json::as_array))
        .is_some_and(|l| l.iter().any(|v| v == "none"));
    if none {
        vec![]
    } else if modes.is_empty() {
        FAN_MODES.to_vec()
    } else {
        modes
    }
}

/// `w100Fallback`: what a mode the options don't allow goes back to.
fn fallback(allowed: &[&'static str], previous: Option<&str>) -> &'static str {
    (allowed.iter().find(|m| Some(**m) == previous)).unwrap_or(&allowed[0])
}

/// The protocol the `thermostat_protocol` option forces: whether it is the newer one.
fn forced_protocol(options: &Payload) -> Option<bool> {
    match options.get_str("thermostat_protocol") {
        Some("legacy") => Some(false),
        Some("ha") => Some(true),
        _ => None,
    }
}

/// `device.meta.w100HaMode`: the thermostat mode of firmware with 0x0174, else `None`.
fn ha_mode(device: &DeviceRecord) -> Option<&Json> {
    device.meta.get("w100HaMode").filter(|v| !v.is_null())
}

/// `w100IsHa`
fn is_ha(device: &DeviceRecord, options: &Payload) -> bool {
    forced_protocol(options).unwrap_or_else(|| ha_mode(device).is_some())
}

fn exposes(device: Option<&DeviceRecord>, options: &Payload) -> Vec<Expose> {
    let names = |names: &[&str]| names.iter().map(ToString::to_string).collect::<Vec<_>>();
    let ha = device.is_some_and(|d| is_ha(d, options));
    let (min, max) = setpoint_range(options);
    // PMTSD only supports whole degrees
    let step = if ha { setpoint_step(options) } else { 1.0 };
    let mut climate = Expose::climate()
        .with_climate_enum_default("system_mode", &names(&allowed_modes(options)))
        .with_setpoint("occupied_heating_setpoint", min, max, step, access::ALL)
        .with_local_temperature(
            access::STATE_GET,
            "Current temperature measured on the device",
        )
        .with_description(
            "Climate control (HVAC Mode & Target Temperature): Use when thermostat_mode is ON. \
             Configure min/max temperature range in device-specific Settings.",
        );
    let fan_modes = allowed_fan_modes(options);
    if !fan_modes.is_empty() {
        climate = climate.with_climate_enum_default("fan_mode", &names(&fan_modes));
    }
    let mut exposes = vec![climate];
    if !ha {
        exposes.push(
            Expose::text("PMTSD_from_W100_Data", access::STATE).with_description(
                "Latest PMTSD values sent by the W100 when manually changed, formatted as \
                 \"YYYY-MM-DD HH:mm:ss_Px_Mx_Tx_Sx_Dx\"",
            ),
        );
    }
    exposes
}

fn options() -> Vec<Expose> {
    let values = |names: &[&str]| names.iter().map(|n| json!(n)).collect::<Vec<_>>();
    let list = |name: &str, item: &str, names: Vec<Json>, description: &str| {
        let item = Expose::enumeration(item, access::SET, names);
        Expose::list(name, access::SET, item)
            .with_length_min(1)
            .with_description(description)
    };
    let mut fan_modes = values(&FAN_MODES);
    fan_modes.push(json!("none"));
    vec![
        Expose::enumeration(
            "thermostat_protocol",
            access::SET,
            values(&["auto", "legacy", "ha"]),
        )
        .with_description(
            "Thermostat protocol: auto (default, detected from the firmware), legacy (PMTSD, \
             older firmware) or ha (0x0174, newer firmware).",
        ),
        Expose::numeric("setpoint_step", access::SET)
            .with_value_min(json!(0.1))
            .with_value_max(json!(1))
            .with_value_step(json!(0.1))
            .with_unit("°C")
            .with_description(
                "Target temperature step (default: 0.5°C). Only supported by newer firmware.",
            ),
        list(
            "system_modes",
            "system_mode",
            values(&SYSTEM_MODES),
            "Modes offered by the thermostat (default: all). Firmware without this setting still \
             offers them, they are then reverted.",
        ),
        list(
            "fan_modes",
            "fan_mode",
            fan_modes,
            "Fan modes offered by the thermostat (default: all), 'none' for no fan. Firmware \
             without this setting still offers them, they are then reverted.",
        ),
    ]
}

/// `w100Thermostat()`: climate exposes and options depending on the protocol, restore and
/// wake-up requests.
pub fn w100_thermostat() -> Extend {
    Extend {
        options: options(),
        dynamic_exposes: vec![Arc::new(exposes)],
        on_event: events::hooks(),
        responders: events::responders(),
        poll: vec![events::watchdog()],
        ..Default::default()
    }
}
