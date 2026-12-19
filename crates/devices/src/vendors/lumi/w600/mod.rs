//! Aqara W600 (WT-A03E), a radiator thermostat: its heartbeat (`w600Heartbeat()`), climate and
//! presets (`w600Thermostat()`, `w600PresetTemperatureTable()`), external temperature
//! (`w600ExternalTempSensor()`), and its schedule (`w600Schedule()`, `w600WeeklySchedule()`),
//! which it downloads as an OTA image.

mod external;
mod heartbeat;
mod image;
mod presets;
mod schedule;
mod thermostat;
mod upload;
mod weekly;

use anyhow::{Result, bail};
use serde_json::{Value as Json, json};

use super::helpers::{lumi, lumi_write};
use crate::utils::date_now;
use crate::{Action, Fields, Meta, Payload, SetMeta, ZclAction, ZclMessage};
use protocol::js;
use protocol::zcl::dt;

pub use external::external_temp_sensor as w600_external_temp_sensor;
pub use heartbeat::heartbeat as w600_heartbeat;
pub use presets::preset_temperature_table as w600_preset_temperature_table;
pub use schedule::schedule as w600_schedule;
pub use thermostat::thermostat as w600_thermostat;
pub use weekly::weekly_schedule as w600_weekly_schedule;

const LUMI: &str = "manuSpecificLumi";
const THERMOSTAT: &str = "hvacThermostat";

/// The attributes of [`LUMI`].
mod attr {
    pub(super) const HEARTBEAT: u16 = 0x00f7;
    pub(super) const SYSTEM_MODE: u16 = 0x0271;
    pub(super) const SCHEDULE: u16 = 0x027d;
    pub(super) const EXTERNAL_SENSOR_STATUS: u16 = 0x027e;
    pub(super) const SENSOR_SOURCE: u16 = 0x0280;
    pub(super) const PRESET: u16 = 0x0311;
    pub(super) const PRESET_TEMPERATURE_TABLE: u16 = 0x0317;
    pub(super) const VALVE_POSITION: u16 = 0x0360;
    pub(super) const SENSOR_BINDING: u16 = 0xfff2;
}

/// `W600_PRESET_ID_BY_NAME`, in the order of `W600_PRESET_ORDER`.
const PRESETS: [(&str, u8); 5] = [
    ("home", 1),
    ("away", 2),
    ("sleep", 3),
    ("vacation", 5),
    ("wind_down", 6),
];

/// The value of a numbered attribute in a message.
fn attribute(msg: &ZclMessage, id: u16) -> Option<&Json> {
    msg.data.get(&id.to_string())
}

/// `msg.data[id] === 1`, `None` without the attribute.
fn is_one(msg: &ZclMessage, id: u16) -> Option<bool> {
    attribute(msg, id).map(|v| v.as_f64() == Some(1.0))
}

/// The bytes of an octet string attribute.
fn bytes(msg: &ZclMessage, id: u16) -> Option<Vec<u8>> {
    serde_json::from_value(attribute(msg, id)?.clone()).ok()
}

/// `writeW600LumiAttribute` of a UINT8
fn write_lumi(id: u16, value: u8) -> Action {
    lumi_write(id, dt::UINT8, json!(value))
}

/// `entity.write("hvacThermostat", {tempSetpointHold})`
fn write_hold(hold: bool) -> ZclAction {
    let value = json!(u8::from(hold));
    ZclAction::write(THERMOSTAT, vec![("tempSetpointHold".into(), None, value)])
}

/// `safeW600Read(device.getEndpoint(1), "manuSpecificLumi", ids)`
fn safe_read(ids: &[u16]) -> Action {
    let read = ZclAction::read(LUMI, ids.iter().map(u16::to_string)).endpoint(1);
    Action::Optional(Box::new(lumi(read)))
}

/// `normalizeW600EnumKey`
fn normalize(value: &Json) -> Option<String> {
    let value = value.as_str()?.trim().to_lowercase();
    let mut key = String::new();
    let mut separated = false;
    for c in value.chars() {
        let separator = c.is_whitespace() || c == '-';
        if !separator {
            key.push(c);
        } else if !separated {
            key.push('_');
        }
        separated = separator;
    }
    Some(key)
}

/// `parseW600EnumName`
fn parse_name(value: &Json, names: &[&'static str], key: &str) -> Result<&'static str> {
    let normalized = normalize(value);
    match names.iter().find(|n| Some(**n) == normalized.as_deref()) {
        Some(name) => Ok(name),
        None => bail!("{key} must be one of: {}", names.join(", ")),
    }
}

/// `parseW600BinaryEnabled` (`parseW600ScheduleEnabled`)
fn binary_enabled(value: &Json) -> Option<bool> {
    match value {
        Json::Bool(b) => Some(*b),
        Json::Number(n) if n.as_f64() == Some(1.0) => Some(true),
        Json::Number(n) if n.as_f64() == Some(0.0) => Some(false),
        Json::String(s) => match s.trim().to_lowercase().as_str() {
            "on" | "true" => Some(true),
            "off" | "false" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// `parseRequiredW600BinaryEnabled`
fn required_binary(value: &Json, key: &str) -> Result<bool> {
    match binary_enabled(value) {
        Some(enabled) => Ok(enabled),
        None => bail!("{key} must be one of: ON, OFF"),
    }
}

/// `parseW600ScheduleEnabled(meta.state?.schedule)`
fn schedule_enabled(state: &Payload) -> Option<bool> {
    state.get("schedule").and_then(binary_enabled)
}

/// `parseW600HeatingEnabled(meta.state?.system_mode)`
fn heating_enabled(state: &Payload) -> Option<bool> {
    match state.get_str("system_mode")? {
        "off" => Some(false),
        "heat" | "auto" => Some(true),
        _ => None,
    }
}

/// `deriveW600SystemMode`
fn system_mode(heating: Option<bool>, schedule: Option<bool>) -> Option<&'static str> {
    match (heating?, schedule) {
        (false, _) => Some("off"),
        (true, Some(true)) => Some("auto"),
        (true, Some(false)) => Some("heat"),
        (true, None) => None,
    }
}

/// `getRequestedW600ScheduleEnabled`: whether the schedule runs after the command, from the
/// command itself, else the state.
fn requested_schedule(set: &SetMeta) -> Result<Option<bool>> {
    if let Some(schedule) = set.message.defined("schedule") {
        return required_binary(schedule, "schedule").map(Some);
    }
    let requested = set.message.get("system_mode").and_then(normalize);
    Ok(match requested.as_deref() {
        Some("auto") => Some(true),
        Some("heat" | "off") => Some(false),
        _ => schedule_enabled(set.meta.state).or(match set.meta.state.get_str("system_mode") {
            Some("auto") => Some(true),
            Some("heat" | "off") => Some(false),
            _ => None,
        }),
    })
}

/// After a setpoint or preset "none" of the user, the preset the device still reports is taken
/// as "none" for a while (`w600ManualCustomPresetSuppressionUntil`).
#[derive(Default)]
struct Suppression {
    until: u64,
}

impl Suppression {
    const STORE: &str = "w600ManualCustomPresetSuppressionUntil";
    const MS: u64 = 15_000;

    /// `startW600ManualCustomPresetSuppression` / `clearW600ManualCustomPresetSuppression`
    fn set(meta: &Meta, on: bool) {
        let until = if on { date_now() + Self::MS } else { 0 };
        (meta.store).with(meta.device.ieee_addr, Self::STORE, |s: &mut Self| {
            s.until = until;
        });
    }

    /// [`Self::set`] between the requests of a converter.
    fn action(on: bool) -> Action {
        Action::computed(move |cx| {
            Self::set(cx.meta, on);
            vec![]
        })
    }

    /// `isW600ManualCustomPresetSuppressionActive`
    fn active(meta: &Meta) -> bool {
        (meta.store).with(meta.device.ieee_addr, Self::STORE, |s: &mut Self| {
            s.until > date_now()
        })
    }
}

/// `Number(value)`, which must be finite.
fn finite_number(value: &Json, key: &str) -> Result<f64> {
    let number = js::number(value);
    if !number.is_finite() {
        bail!("{key} must be a number");
    }
    Ok(number)
}
