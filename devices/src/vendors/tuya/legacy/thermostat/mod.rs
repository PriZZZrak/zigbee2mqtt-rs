//! herdsman's legacy Tuya datapoint thermostats (lib/legacy.ts): the shared `tuya_thermostat`
//! family, ETOP's `etop_thermostat` and the weekly schedule (`tuya_thermostat_weekly_schedule`).
//!
//! herdsman reads the definition's meta in these converters (`tuyaThermostatPreset`,
//! `tuyaThermostatSystemMode`, `tuyaThermostatPresetToSystemMode`, `thermostat.weeklySchedule*`);
//! here they are the converters' arguments, [`ThermostatMeta`] and [`WeeklySchedule`].

mod etop;
mod evanell;
mod hy;
mod moes_s;
mod saswell;
mod schedule;
mod tuya;
mod woox;
mod x5h;
mod zs;

pub use etop::{fz_etop_thermostat, tz_etop_thermostat_away_mode, tz_etop_thermostat_system_mode};
pub use evanell::*;
pub use hy::*;
pub use moes_s::*;
pub use saswell::*;
pub use schedule::{WeeklySchedule, fz_weekly_schedule, tz_weekly_schedule};
pub use tuya::*;
pub use woox::*;
pub use x5h::*;
pub use zs::*;

use anyhow::Result;
use serde_json::{Value as Json, json};

use super::super::datapoints::send_datapoint;
use super::super::dp_type;
use crate::{Action, Payload, SetResult, ToZigbee};
use protocol::js;

/// `dataPoints` of the thermostats
mod dp {
    pub const STATE: u8 = 1;
    pub const HEATING_SETPOINT: u8 = 2;
    pub const LOCAL_TEMP: u8 = 3;
    pub const MODE: u8 = 4;
    pub const FAN_MODE: u8 = 5;
    pub const CHILD_LOCK: u8 = 7;
    pub const ETOP_ERROR_STATUS: u8 = 13;
    pub const RUNNING_STATE: u8 = 14;
    pub const SITERWELL_WINDOW_DETECTION: u8 = 18;
    pub const VALVE_DETECTION: u8 = 20;
    pub const BATTERY: u8 = 21;
    pub const TEMP_CALIBRATION: u8 = 44;
    pub const MIN_TEMP: u8 = 102;
    pub const MAX_TEMP: u8 = 103;
    pub const WINDOW_DETECTION: u8 = 104;
    pub const BOOST_TIME: u8 = 105;
    pub const FORCE_MODE: u8 = 106;
    pub const COMFORT_TEMP: u8 = 107;
    pub const ECO_TEMP: u8 = 108;
    pub const VALVE_POS: u8 = 109;
    pub const BATTERY_LOW: u8 = 110;
    pub const WEEK_FORMAT: u8 = 111;
    pub const SCHEDULE_WORKDAY: u8 = 112;
    pub const SCHEDULE_HOLIDAY: u8 = 113;
    pub const AWAY_TEMP: u8 = 114;
    pub const WINDOW_OPEN: u8 = 115;
    pub const AUTO_LOCK: u8 = 116;
    pub const AWAY_DAYS: u8 = 117;
    pub const SASWELL_SCHEDULE_SET: u8 = 109;
}

/// `thermostatWeekFormat`
const WEEK_FORMATS: [&str; 3] = ["5+2", "6+1", "7"];

/// A lookup of herdsman's meta, `{0: "away", 1: "schedule", ..}`, by ascending key.
pub type ModeTable = Vec<(u8, String)>;

/// The meta the `tuya_thermostat` converters read: `tuyaThermostatPreset`,
/// `tuyaThermostatSystemMode` and `tuyaThermostatPresetToSystemMode`.
#[derive(Clone, Debug, Default)]
pub struct ThermostatMeta {
    pub presets: ModeTable,
    pub system_modes: ModeTable,
    pub preset_to_system_mode: ModeTable,
}

/// `table[key]`
fn name_of<'a>(table: &'a ModeTable, key: &Json) -> Option<&'a str> {
    let key = u8::try_from(key.as_u64()?).ok()?;
    table
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, n)| n.as_str())
}

/// `utils.getKey(table, value, null, Number)`
fn key_of(table: &ModeTable, value: &Json) -> Option<u8> {
    let value = value.as_str()?;
    table.iter().find(|(_, n)| n == value).map(|(k, _)| *k)
}

/// `lookup[value]` of a list indexed from 0 (`undefined` past its end).
fn indexed<'a>(names: &[&'a str], value: &Json) -> Option<&'a str> {
    names.get(usize::try_from(value.as_u64()?).ok()?).copied()
}

/// `sendDataPointBool(entity, dp, on)`
fn send_bool(dp: u8, on: bool) -> Result<Action> {
    send_datapoint(dp, dp_type::BOOL, &json!(on))
}

/// `sendDataPointValue(entity, dp, value)`
fn send_value(dp: u8, value: &Json) -> Result<Action> {
    send_datapoint(dp, dp_type::VALUE, value)
}

/// `sendDataPointEnum(entity, dp, value)`
fn send_enum(dp: u8, value: u8) -> Result<Action> {
    send_datapoint(dp, dp_type::ENUM, &json!(value))
}

/// `sendDataPointRaw(entity, dp, Buffer.from(bytes))`
fn send_raw(dp: u8, bytes: &[u8]) -> Result<Action> {
    send_datapoint(dp, dp_type::RAW, &json!(bytes))
}

/// `Buffer.from([value])`: a number modulo 256 (NaN, `undefined` are 0).
fn byte(value: &Json) -> u8 {
    js::to_uint32(js::number(value)).to_le_bytes()[0]
}

/// `Number.parseFloat((value / by).toFixed(1))`
fn divided(value: &Json, by: f64) -> Json {
    let fixed = js::to_fixed(js::number(value) / by, 1);
    crate::number::number_json(fixed.parse().unwrap_or(f64::NAN))
}

/// `Number.parseFloat((value / 10).toFixed(1))`
fn tenths(value: &Json) -> Json {
    divided(value, 10.0)
}

/// A `convertSet` result of one action, without state.
fn done(action: Action) -> Result<SetResult> {
    Ok(SetResult {
        actions: vec![action],
        state: Payload::new(),
    })
}

/// A `convertSet` sending one datapoint, without state.
fn tz(key: &'static str, f: fn(&Json) -> Result<Action>) -> ToZigbee {
    ToZigbee::new([key]).on_set(move |_, value, _| done(f(value)?))
}

/// A `convertSet` result of `actions`, without state.
fn actions(actions: Vec<Action>) -> Result<SetResult> {
    Ok(SetResult {
        actions,
        state: Payload::new(),
    })
}

/// `Math.round(value * 10)`
fn round_tenths(value: &Json) -> Json {
    crate::number::number_json(js::math_round(js::number(value) * 10.0))
}

/// The `"HH:MM/T°C"` entries of a schedule's text, `count` of them separated by `sep`, as
/// `[hour, minute, temperature * scale]` bytes (`..._schedule_programming_mode`).
fn programming(text: &str, sep: &str, count: usize, scale: f64) -> Result<Vec<u8>> {
    let items: Vec<&str> = text.split(sep).collect();
    let mut payload = Vec::with_capacity(count * 3);
    for i in 0..count {
        let Some(item) = items.get(i) else {
            anyhow::bail!("Cannot read properties of undefined (reading 'split')");
        };
        // `parseInt(undefined)` is NaN, which passes the range check
        let int = |s: Option<&str>| s.map_or(f64::NAN, |s| js::parse_int(&json!(s)));
        let mut parts = item.split('/');
        let mut hm = parts.next().unwrap_or_default().split(':');
        let (hour, minute) = (int(hm.next()), int(hm.next()));
        let temperature = int(parts.next());
        #[expect(
            clippy::manual_range_contains,
            reason = "NaN passes the comparisons, as in herdsman"
        )]
        if hour < 0.0
            || hour >= 24.0
            || minute < 0.0
            || minute >= 60.0
            || temperature < 5.0
            || temperature >= 35.0
        {
            anyhow::bail!("Invalid hour, minute or temperature of:{item}");
        }
        payload.extend([hour, minute, temperature * scale].map(|v| byte(&json!(v))));
    }
    Ok(payload)
}

/// `value < 0 ? 0xffffffff + value + 1 : value`: a negative number as a 32-bit two's
/// complement.
fn unsigned(n: f64) -> f64 {
    if n < 0.0 {
        f64::from(u32::MAX) + n + 1.0
    } else {
        n
    }
}

/// `utils.getKey(thermostatWeekFormat, value, value, Number)` as an enum byte: the index of the
/// format, else the value itself.
fn week_key(value: &Json) -> u8 {
    value
        .as_str()
        .and_then(|v| WEEK_FORMATS.iter().position(|w| *w == v))
        .and_then(|i| u8::try_from(i).ok())
        .unwrap_or_else(|| byte(value))
}
