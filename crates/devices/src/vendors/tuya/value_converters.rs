//! herdsman `tuya.valueConverter` / `tuya.valueConverterBasic`: datapoint value <-> state value.

use anyhow::{Result, bail};
use serde_json::{Map, Value as Json, json};

use super::breakers::Breakers;
use super::decoders::{
    circuit_breaker_faults, cycle_schedule, inching_from, inching_to, on_off_with_zeros,
    phase_variant2, phase_variant4, phase_variant5,
};
use super::holiday_values;
use super::lookups::ConditionalLookup;
use super::power_mode;
use super::schedule_values;
use super::text;
use super::thermostat_values::{
    ModeMap, ScheduleRange, holiday_start_stop_from, holiday_start_stop_to, schedule_from,
    schedule_to, system_mode_and_preset_from, tv02_datapoint, tv02_frost_protection_from,
    tv02_frost_protection_to, tv02_system_mode_from, tv02_system_mode_to, zwt198_schedule_from,
    zwt198_schedule_to,
};
use super::thresholds::{self, Thresholds};
use crate::extends::invert_cover;
use crate::light::map_number_range;
use crate::number::number_json;
use crate::script::ScriptTo;
use crate::utils::get_from_lookup;
use crate::{Fields, Meta, ScriptClosure, SetMeta, ZclMessage};
use protocol::js;
use protocol::js::buffer::base64_decode;
use protocol::types::{OnOff, OpenClose};

/// What `to(value, meta)` gives `tuya.tz.datapoints`: a value it sends, or the actions of a
/// converter that sends itself (herdsman's `to` awaiting `sendDataPoint*` and returning
/// `undefined`).
#[derive(Clone, Debug)]
pub enum ToDevice {
    Value(DpValue),
    Sent(Vec<crate::Action>),
}

/// A converted state value, as the type decides how `tuya.tz.datapoints` sends it.
#[derive(Clone, Debug, PartialEq)]
pub enum DpValue {
    Bool(bool),
    Number(f64),
    Enum(u8),
    Str(String),
    Raw(Vec<u8>),
}

impl DpValue {
    /// The datapoint of a plain state value (`valueConverter.raw`): its JSON type decides.
    fn from_json(v: &Json) -> Result<Self> {
        Ok(match v {
            Json::Bool(b) => Self::Bool(*b),
            Json::Number(n) => Self::Number(n.as_f64().unwrap_or(f64::NAN)),
            Json::String(s) => Self::Str(s.clone()),
            Json::Array(a) => Self::Raw(
                a.iter()
                    .map(|b| b.as_u64().and_then(|b| u8::try_from(b).ok()).unwrap_or(0))
                    .collect(),
            ),
            // `tuya.enum(n)`, returned by a script's `to` as `tuya::enum_(n)`
            Json::Object(_) if let Some(n) = enum_of(v) => Self::Enum(n?),
            other => bail!("Don't know how to send type '{}'", js::type_of(other)),
        })
    }
}

/// The key of the map `tuya::enum_(n)` gives scripts (herdsman's `tuya.enum(n)`): `#{ tuya_enum: n }`.
pub const ENUM_KEY: &str = "tuya_enum";

/// The `n` of a `tuya::enum_(n)` value; `None` for any other value.
pub fn enum_of(v: &Json) -> Option<Result<u8>> {
    let o = v.as_object().filter(|o| o.len() == 1)?;
    let n = o.get(ENUM_KEY)?;
    Some(
        n.as_u64()
            .and_then(|n| u8::try_from(n).ok())
            .ok_or_else(|| anyhow::anyhow!("tuya::enum_ out of range: {n}")),
    )
}

/// A value of a lookup table (`true`, `1`, `tuya.enum(1)` or `"name"`).
#[derive(Clone, Debug, PartialEq)]
pub enum LookupValue {
    Bool(bool),
    Number(f64),
    Enum(u8),
    /// A string datapoint value
    Str(String),
}

impl LookupValue {
    /// `i[1].valueOf() === v`
    fn matches(&self, v: &Json) -> bool {
        match self {
            Self::Bool(b) => v.as_bool() == Some(*b),
            Self::Number(n) => v.as_f64() == Some(*n),
            Self::Enum(n) => v.as_f64() == Some(f64::from(*n)),
            Self::Str(s) => v.as_str() == Some(s),
        }
    }

    fn encode(&self) -> DpValue {
        match self {
            Self::Bool(b) => DpValue::Bool(*b),
            Self::Number(n) => DpValue::Number(*n),
            Self::Enum(n) => DpValue::Enum(*n),
            Self::Str(s) => DpValue::Str(s.clone()),
        }
    }

    fn display(&self) -> String {
        match self {
            Self::Bool(b) => b.to_string(),
            Self::Number(n) => number_json(*n).to_string(),
            Self::Enum(n) => n.to_string(),
            Self::Str(s) => s.clone(),
        }
    }
}

/// The state values a datapoint converts to: one value under the entry's key, or several
/// properties (entries without a key); `None` is `undefined` (nothing is published). `extra` is
/// what herdsman `publish`es from the converter.
#[derive(Debug, Default)]
pub struct Converted {
    pub value: Option<Json>,
    pub extra: Map<String, Json>,
}

impl From<Json> for Converted {
    fn from(value: Json) -> Self {
        Self {
            value: Some(value),
            extra: Map::new(),
        }
    }
}

/// A herdsman datapoint value converter (`[dp, key, converter]` of `meta.tuyaDatapoints`).
#[derive(Clone, Debug, PartialEq)]
pub enum ValueConverter {
    Raw,
    /// `trueFalse(value)`: `v === value` (from only)
    TrueFalse(f64),
    TrueFalseInvert,
    /// `!!v` (from only)
    Fault,
    /// `lookup(map, fallbackValue)`: a reported value outside the map is `fallback`, or an error
    Lookup {
        table: Vec<(String, LookupValue)>,
        fallback: Option<Json>,
    },
    /// `lookup((options, device) => map, fallbackValue)`: the table depends on the device
    LookupWhen(Box<ConditionalLookup>),
    DivideBy(f64),
    /// `divideByWithLimits(value, min, max)`: `divideBy(value)` with the state clamped to
    /// `min..max` both ways
    DivideByWithLimits {
        value: f64,
        min: f64,
        max: f64,
    },
    PhaseVariant2WithPhase(String),
    PhaseVariant4,
    PhaseVariant5,
    /// `circuitBreakerFaults` / `circuitBreakerFaults1` (magnetism reported as negative power)
    CircuitBreakerFaults {
        negative_power: bool,
    },
    Threshold(Thresholds),
    /// `valueConverterBasic.thresholdBlocks([[code, name], ..])`: `<name>_breaker` and
    /// `<name>_threshold` per code (keyless when read)
    ThresholdBlocks(Vec<(u8, String)>),
    /// `threshold` (read only), `threshold_2`, `threshold_3`
    Breakers(Breakers),
    /// `reset`, `dismiss`, `refresh`, `autoAdjustment`, `switchStates`, `energyBalanceAdd`:
    /// write-only commands reporting a fixed value
    Command(CommandKind),
    OnOffWithZeros,
    OnOffFingerbot,
    CycleSchedule,
    InchingSwitch2,
    /// `valueConverterBasic.scale(min1, max1, min2, max2)`: state min1..max1, datapoint min2..max2
    Scale([f64; 4]),
    /// `multiplyBy(n)`: state = dp * n
    MultiplyBy(f64),
    /// `divideByFromOnly(n)`: state = dp / n, written as it is
    DivideByFromOnly(f64),
    /// `twosComplementWithBitsizeScaled(bits, scale)`
    TwosComplement {
        bits: u32,
        scale: f64,
    },
    /// `static(value)`: always `value` (from only)
    Static(Json),
    /// `onOffNotStrict`: any truthy value is ON
    OnOffNotStrict,
    /// `phaseVariant1` / `phaseVariant2` / `phaseVariant3`: voltage / current (/ power) of raw bytes
    PhaseVariant(u8),
    /// `power`: values above 0x0fffffff are negative
    Power,
    /// `plus1`
    Plus1,
    /// Names of the M8Pro / M9Pro switches: UTF-8 bytes as 4 hex digits each, written
    /// truncated to `truncate` characters (the inline `utf8bytes ... padStart(4, "0")` pair)
    HexUtf8 {
        truncate: Option<usize>,
    },
    /// `utf8String`: a string datapoint holding UTF-8 bytes
    Utf8String,
    /// `utf16BEHexString`: a string as the hex of its UTF-16BE code units
    Utf16BeHex,
    /// Zemismart's button names: the bytes as UTF-8 (`TextDecoder`), written as the UTF-8 of the
    /// first `n` UTF-16 code units (the inline `TextEncoder` pair)
    Utf8Bytes(usize),
    /// A byte per character (`String.fromCharCode`), written as the char codes of the first `n`
    /// UTF-16 code units (the inline `charCodeAt` pair)
    CharCodes(usize),
    /// The `from` and the `to` of inline functions, each the same as a converter's side (`(v) =>
    /// v` is [`Raw`](Self::Raw)); a missing side neither reads nor writes
    Split {
        from: Option<Box<ValueConverter>>,
        to: Option<Box<ValueConverter>>,
    },
    /// An inline `from` of a keyless datapoint returning another converter's value under a key,
    /// `(v, ..) => ({ position: tvc.coverPosition.from(v, ..) })`; it can't write
    Keyed {
        key: String,
        from: Box<ValueConverter>,
    },
    /// A side written in the script (`from: |v, meta| ..`, `to: |v, meta| ..`); `()` is
    /// `undefined`: nothing is published, or nothing is sent
    Script(ScriptClosure),
    /// `coverPosition` / `coverPositionInverted` (`invert_cover` option); publishes the state
    /// (0 is CLOSE) before the position
    CoverPosition {
        inverted: bool,
    },
    /// `setLimit`: a limit can't be unset
    SetLimit,
    /// `tubularMotorDirection`: normal / reversed, a reported string "back" is reversed
    TubularMotorDirection,
    /// `localTemperatureCalibration` (`wrap` 4096, `above` 4000: 12 bit two's complement) and
    /// `localTemperatureCalibration_256` (256, 200): a value above `above` is negative
    LocalTemperatureCalibration {
        wrap: f64,
        above: f64,
    },
    /// `waterConsumption`: bytes 4..8 (a big endian int32) / 1000, 0 for fewer bytes (from only)
    WaterConsumption,
    /// `thermostatScheduleDayMultiDP` / `...WithDayNumber(day, transitions)`: "HH:MM/T.T" * n,
    /// raw `[day (0), hour, minute, temperature * 10 (u16 BE)] * n`
    ScheduleDay {
        day: u8,
        transitions: usize,
        range: ScheduleRange,
    },
    /// `thermostatScheduleDaySingleDP` (TV02): "HH:MM/T" periods of a day, sent for the days
    /// the state's `working_day` groups
    ScheduleDaySingleDp,
    /// `thermostatScheduleDayMultiDP_TRV602Z` and `..._WithDayNumber(day)`: "HH:MM/T.T/P" x 6
    Trv602zSchedule {
        day: Option<u8>,
    },
    /// `thermostatScheduleDayMultiDP_TRV603WZ`: "HH:MM/T.T" pairs
    Trv603wzSchedule,
    /// `thermostatSchedule`: a list of schedules, sent as base64 text
    Schedules,
    /// `thermostatHolidayStartStopUnixTS`: "YYYY/MM/DD HH:MM | YYYY/MM/DD HH:MM" as two Unix times
    HolidayUnixTs,
    /// AR331Pro's `ar331ProHolidayTimeConverter`: the same, little endian after a prefix byte
    HolidayUnixLe,
    /// `PO_BOCO_ELEC_schedule(day)`: "mode / HH:MM / mode .." of a pilot wire heater
    PilotWireSchedule {
        day: u8,
    },
    /// `PO_BOCO_ELEC_holiday`: "YYYY/MM/DD HH:MM | YYYY/MM/DD HH:MM | mode"
    PilotWireHoliday,
    /// `schedule` of the fan coil thermostats (BAC-002-ALZB, ST001), "HH:MM/T" x 12, published
    /// as `schedule_text` too; written to datapoint 101 ([`ValueConverter::datapoint`])
    WeekSegments,
    /// `ZWT198_schedule`: `schedule_weekday` and `schedule_holiday` in one raw datapoint
    Zwt198Schedule,
    /// The power of a thermostat that reports it apart from its mode ([`power_mode`]), with the
    /// mode assumed until it reports one
    PowerState(String),
    /// The mode of such a thermostat, by number
    PoweredMode {
        modes: Vec<String>,
        fallback: Option<String>,
    },
    /// `thermostatSystemModeAndPreset(toKey)`: one datapoint for `preset` and `system_mode`
    SystemModeAndPreset {
        to_preset: bool,
    },
    /// `thermostatSystemModeAndPresetMap({fromMap, toMap})`
    SystemModeAndPresetMap(ModeMap),
    /// `tv02Preset()`
    Tv02Preset,
    /// `thermostatHolidayStartStop`: the holiday's start and end as digits
    HolidayStartStop,
    /// `TV02SystemMode`: `system_mode` and `heating_stop` (keyless when read); sends datapoint
    /// 107 or the preset ([`ValueConverter::datapoint`])
    Tv02SystemMode,
    /// `TV02FrostProtection` (keyless when read); sends datapoint 10 or the preset
    Tv02FrostProtection,
    /// `errorOrBatteryLow`: battery low when 1, the value published as `error` first
    ErrorOrBatteryLow,
}

/// The write-only datapoints of [`ValueConverter::Command`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandKind {
    Reset,
    Dismiss,
    Refresh,
    AutoAdjustment,
    SwitchStates,
    EnergyBalanceAdd,
}

fn lookup(entries: &[(&str, LookupValue)]) -> ValueConverter {
    ValueConverter::Lookup {
        table: entries
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect(),
        fallback: None,
    }
}

impl ValueConverter {
    /// The converter with herdsman's name (`tuya.valueConverter.<name>`).
    pub fn named(name: &str) -> Option<Self> {
        use LookupValue::{Bool, Enum, Number};
        Some(match name {
            "raw" | "countdown" => Self::Raw,
            "trueFalse0" | "trueFalseEnum0" => Self::TrueFalse(0.0),
            "trueFalse1" | "trueFalseEnum1" => Self::TrueFalse(1.0),
            // `inverse` is `trueFalseInvert`: `!v` both ways
            "trueFalseInvert" | "inverse" => Self::TrueFalseInvert,
            "fault" => Self::Fault,
            "onOff" => lookup(&[("ON", Bool(true)), ("OFF", Bool(false))]),
            "lockUnlock" => lookup(&[("LOCK", Bool(true)), ("UNLOCK", Bool(false))]),
            "powerOnBehavior" => lookup(&[
                ("off", Number(0.0)),
                ("on", Number(1.0)),
                ("previous", Number(2.0)),
            ]),
            "powerOnBehaviorEnum" => {
                lookup(&[("off", Enum(0)), ("on", Enum(1)), ("previous", Enum(2))])
            }
            "batteryState" => lookup(&[
                ("low", Number(0.0)),
                ("medium", Number(1.0)),
                ("high", Number(2.0)),
            ]),
            "temperatureUnit" => lookup(&[("celsius", Number(0.0)), ("fahrenheit", Number(1.0))]),
            "temperatureUnitEnum" => lookup(&[("celsius", Enum(0)), ("fahrenheit", Enum(1))]),
            "alarmStatus" => lookup(&[("normal", Enum(0)), ("alarm", Enum(1))]),
            "sensitivity" => lookup(&[("low", Enum(0)), ("middle", Enum(1)), ("high", Enum(2))]),
            "alarmMode" => lookup(&[("arm", Enum(0)), ("silent", Enum(1)), ("disarm", Enum(2))]),
            "circuitBreakerStatus" => lookup(&[
                ("off", Enum(0)),
                ("consumption", Enum(1)),
                ("production", Enum(2)),
            ]),
            "divideBy2" => Self::DivideBy(2.0),
            "divideBy10" => Self::DivideBy(10.0),
            "divideBy100" => Self::DivideBy(100.0),
            "divideBy1000" => Self::DivideBy(1000.0),
            "phaseVariant4" => Self::PhaseVariant4,
            "phaseVariant5" => Self::PhaseVariant5,
            "thermostatHolidayStartStop" => Self::HolidayStartStop,
            "TV02SystemMode" => Self::Tv02SystemMode,
            "TV02FrostProtection" => Self::Tv02FrostProtection,
            "circuitBreakerFaults" => Self::CircuitBreakerFaults {
                negative_power: false,
            },
            "circuitBreakerFaults1" => Self::CircuitBreakerFaults {
                negative_power: true,
            },
            "utf8String" => Self::Utf8String,
            "threshold" => Self::Breakers(Breakers::Threshold),
            "threshold_2" => Self::Breakers(Breakers::Threshold2),
            "threshold_3" => Self::Breakers(Breakers::Threshold3),
            "threshold_4" => Self::Threshold(Thresholds::Set1),
            "threshold_5" => Self::Threshold(Thresholds::Set2OverCurrent),
            "threshold_6" => Self::Threshold(Thresholds::Set3),
            "threshold_7" => Self::Threshold(Thresholds::Set1Rs485),
            "threshold_8" => Self::Threshold(Thresholds::Set2ReportingInterval),
            "reset" => Self::Command(CommandKind::Reset),
            "dismiss" => Self::Command(CommandKind::Dismiss),
            "refresh" => Self::Command(CommandKind::Refresh),
            "autoAdjustment" => Self::Command(CommandKind::AutoAdjustment),
            "switchStates" => Self::Command(CommandKind::SwitchStates),
            "energyBalanceAdd" => Self::Command(CommandKind::EnergyBalanceAdd),
            "onOffWithZeros" => Self::OnOffWithZeros,
            "onOffFingerbot" => Self::OnOffFingerbot,
            "cycleSchedule" => Self::CycleSchedule,
            "inchingSwitch2" => Self::InchingSwitch2,
            "scale0_254to0_1000" => Self::Scale([0.0, 254.0, 0.0, 1000.0]),
            "scale0_1to0_1000" => Self::Scale([0.0, 1.0, 0.0, 1000.0]),
            "multiplyBy10" => Self::MultiplyBy(10.0),
            "divideBy10FromOnly" => Self::DivideByFromOnly(10.0),
            "twosComplement8Bit" => Self::TwosComplement {
                bits: 8,
                scale: 1.0,
            },
            "twosComplement8BitScaled10x" => Self::TwosComplement {
                bits: 8,
                scale: 10.0,
            },
            "onOffNotStrict" => Self::OnOffNotStrict,
            "phaseVariant1" => Self::PhaseVariant(1),
            "phaseVariant2" => Self::PhaseVariant(2),
            "phaseVariant3" => Self::PhaseVariant(3),
            "power" => Self::Power,
            "plus1" => Self::Plus1,
            "utf16BEHexString" => Self::Utf16BeHex,
            "coverPosition" => Self::CoverPosition { inverted: false },
            "coverPositionInverted" => Self::CoverPosition { inverted: true },
            "setLimit" => Self::SetLimit,
            "tubularMotorDirection" => Self::TubularMotorDirection,
            "localTemperatureCalibration" => Self::LocalTemperatureCalibration {
                wrap: 4096.0,
                above: 4000.0,
            },
            "localTemperatureCalibration_256" => Self::LocalTemperatureCalibration {
                wrap: 256.0,
                above: 200.0,
            },
            "waterConsumption" => Self::WaterConsumption,
            "errorOrBatteryLow" => Self::ErrorOrBatteryLow,
            "ZWT198_schedule" => Self::Zwt198Schedule,
            "thermostatScheduleDaySingleDP" => Self::ScheduleDaySingleDp,
            "thermostatScheduleDayMultiDP_TRV602Z" => Self::Trv602zSchedule { day: None },
            "thermostatScheduleDayMultiDP_TRV603WZ" => Self::Trv603wzSchedule,
            "thermostatSchedule" => Self::Schedules,
            "thermostatHolidayStartStopUnixTS" => Self::HolidayUnixTs,
            "ar331ProHolidayTime" => Self::HolidayUnixLe,
            "PO_BOCO_ELEC_holiday" => Self::PilotWireHoliday,
            "weekSegments" => Self::WeekSegments,
            "thermostatScheduleDayMultiDP" => Self::ScheduleDay {
                day: 0,
                transitions: 4,
                range: ScheduleRange::default(),
            },
            other => return super::value_lookups::named_lookup(other).map(lookup),
        })
    }

    /// Whether the converter reads datapoints (herdsman `dpEntry[2].from`).
    pub fn can_get(&self) -> bool {
        !matches!(self, Self::Split { from: None, .. })
    }

    /// The datapoint [`encode`](Self::encode)'s value goes to when it isn't its entry's
    /// (a `to` sending a datapoint of its own).
    pub fn datapoint(&self, v: &DpValue) -> Option<u8> {
        match self {
            Self::Tv02SystemMode => Some(tv02_datapoint(false, v)),
            Self::Tv02FrostProtection => Some(tv02_datapoint(true, v)),
            Self::WeekSegments => Some(101),
            Self::Split { to: Some(to), .. } => to.datapoint(v),
            _ => None,
        }
    }

    /// Whether the converter can write (herdsman `dpEntry[2].to`).
    pub fn can_set(&self) -> bool {
        if let Self::Split { to, .. } = self {
            return to.as_ref().is_some_and(|to| to.can_set());
        }
        !matches!(
            self,
            Self::TrueFalse(_)
                | Self::Fault
                | Self::PhaseVariant2WithPhase(_)
                | Self::PhaseVariant4
                | Self::PhaseVariant5
                | Self::CircuitBreakerFaults { .. }
                | Self::CycleSchedule
                | Self::Static(_)
                | Self::ErrorOrBatteryLow
                | Self::PhaseVariant(_)
                | Self::Power
                | Self::WaterConsumption
                | Self::Breakers(Breakers::Threshold)
                | Self::Keyed { .. }
        )
    }

    /// `from(value, meta)`: the state value of a datapoint value (`getDataValue`).
    pub fn decode(&self, v: &Json, meta: &Meta) -> Result<Converted> {
        self.decode_in(v, meta, None)
    }

    /// [`Self::decode`] of a datapoint of `msg` (herdsman's `from(value, meta, options, publish,
    /// msg)`; a script `from` finds it as `meta.msg`).
    pub fn decode_in(&self, v: &Json, meta: &Meta, msg: Option<&ZclMessage>) -> Result<Converted> {
        Ok(match self {
            Self::Raw => v.clone().into(),
            Self::TrueFalse(t) => json!(v.as_f64() == Some(*t)).into(),
            Self::TrueFalseInvert => json!(!js::truthy(v)).into(),
            Self::Fault => json!(js::truthy(v)).into(),
            Self::Lookup { table, fallback } => match (lookup_from(table, v), fallback) {
                (Err(_), Some(f)) => f.clone().into(),
                (r, _) => r?.into(),
            },
            Self::LookupWhen(l) => {
                let table = l.table(meta.options, meta.device);
                match (lookup_from(table, v), &l.fallback) {
                    (Err(_), Some(f)) => f.clone().into(),
                    (r, _) => r?.into(),
                }
            }
            Self::DivideBy(n) => number_json(js::number(v) / n).into(),
            // `v / value > max ? max : Math.max(v / value, min)`
            Self::DivideByWithLimits { value, min, max } => {
                let d = js::number(v) / value;
                number_json(if d > *max { *max } else { d.max(*min) }).into()
            }
            Self::PhaseVariant2WithPhase(phase) => phase_variant2(&bytes(v), phase).into(),
            Self::PhaseVariant4 => phase_variant4(&bytes(v))?.into(),
            Self::PhaseVariant5 => phase_variant5(&bytes(v)).into(),
            Self::CircuitBreakerFaults { negative_power } => {
                circuit_breaker_faults(v, *negative_power).into()
            }
            Self::Threshold(t) => Json::Object(t.parse(&bytes(v))?).into(),
            Self::ThresholdBlocks(alarms) => {
                Json::Object(thresholds::blocks_from(v, alarms)).into()
            }
            Self::Breakers(b) => Json::Object(b.parse(&bytes(v))).into(),
            Self::Command(CommandKind::EnergyBalanceAdd) => json!(0).into(),
            Self::Command(_) => json!("idle").into(),
            Self::OnOffWithZeros => on_off_with_zeros(v, meta),
            Self::OnOffFingerbot => Converted {
                value: Some(OnOff::from(js::truthy(v)).into()),
                extra: Map::from_iter([("switch_states".to_string(), json!("idle"))]),
            },
            Self::CycleSchedule => cycle_schedule(&bytes(v)).into(),
            Self::InchingSwitch2 => inching_from(&bytes(v))?.into(),
            Self::Scale([a, b, c, d]) => {
                number_json(map_number_range(js::number(v), *c, *d, *a, *b, 0)).into()
            }
            Self::MultiplyBy(n) => number_json(js::number(v) * n).into(),
            Self::DivideByFromOnly(n) => number_json(js::number(v) / n).into(),
            Self::TwosComplement { bits, scale } => {
                let (n, limit) = (js::number(v), f64::from(2u32.pow(bits - 1)));
                let signed = if n >= limit {
                    n - f64::from(2u32.pow(*bits))
                } else {
                    n
                };
                number_json(signed / scale).into()
            }
            Self::Static(value) => value.clone().into(),
            Self::OnOffNotStrict => Json::from(OnOff::from(js::truthy(v))).into(),
            Self::PhaseVariant(n) => phase_variant(*n, &bytes(v)).into(),
            Self::Power => {
                let n = js::number(v);
                number_json(if n > f64::from(0x0fff_ffffu32) {
                    -(f64::from(0x1999_999cu32) - n)
                } else {
                    n
                })
                .into()
            }
            Self::Plus1 => number_json(js::number(v) + 1.0).into(),
            Self::HexUtf8 { .. } => json!(text::hex_utf8_decode(&js::string(v))).into(),
            Self::Utf16BeHex => json!(text::utf16_be_hex_decode(v)?).into(),
            Self::Utf8Bytes(_) => json!(String::from_utf8_lossy(&bytes(v))).into(),
            // `v ? Buffer.from(v, "latin1").toString("utf8") : ""`
            Self::Utf8String => json!(if js::truthy(v) {
                text::latin1_to_utf8(&js::string(v))
            } else {
                String::new()
            })
            .into(),
            Self::CharCodes(_) => {
                json!(bytes(v).into_iter().map(char::from).collect::<String>()).into()
            }
            Self::Split {
                from: Some(from), ..
            } => return from.decode_in(v, meta, msg),
            Self::Split { from: None, .. } => bail!("No datapoint converter from the device"),
            Self::Keyed { key, from } => {
                let inner = from.decode_in(v, meta, msg)?;
                let mut value = Map::new();
                value.extend(inner.value.map(|v| (key.clone(), v)));
                Converted {
                    value: Some(Json::Object(value)),
                    extra: inner.extra,
                }
            }
            Self::Script(f) => {
                let out = f.call_value_from(v, meta, msg)?;
                Converted {
                    value: out.value,
                    extra: out.state,
                }
            }
            Self::CoverPosition { inverted } => {
                let n = js::number(v);
                let position = if invert_cover(meta) != *inverted {
                    100.0 - n
                } else {
                    n
                };
                let state = OpenClose::closed(position == 0.0);
                Converted {
                    value: Some(number_json(position)),
                    extra: Map::from_iter([("state".to_string(), state.into())]),
                }
            }
            Self::SetLimit => v.clone().into(),
            Self::LocalTemperatureCalibration { wrap, above } => {
                let n = js::number(v);
                number_json(if n > *above { n - wrap } else { n }).into()
            }
            Self::WaterConsumption => {
                let b = bytes(v);
                number_json(match b.get(4..8) {
                    // `(b[4] << 24) + (b[5] << 16) + ..`: the first term is an int32
                    Some(&[b4, b5, b6, b7]) => {
                        let high = f64::from(i32::from_be_bytes([b4, 0, 0, 0]));
                        (high + f64::from(u32::from_be_bytes([0, b5, b6, b7]))) / 1000.0
                    }
                    _ => 0.0,
                })
                .into()
            }
            Self::ScheduleDay {
                transitions, range, ..
            } => json!(schedule_from(&bytes(v), *transitions, *range)).into(),
            Self::Zwt198Schedule => zwt198_schedule_from(&bytes(v))?.into(),
            Self::ScheduleDaySingleDp => json!(schedule_values::single_dp_from(&bytes(v))).into(),
            Self::Trv602zSchedule { .. } => json!(schedule_values::trv602z_from(&bytes(v))).into(),
            Self::Trv603wzSchedule => json!(schedule_values::trv603wz_from(&bytes(v))).into(),
            Self::HolidayUnixTs => json!(holiday_values::holiday_unix_from(&bytes(v))).into(),
            Self::HolidayUnixLe => json!(holiday_values::holiday_unix_le_from(&bytes(v))).into(),
            Self::PilotWireSchedule { .. } => {
                json!(schedule_values::pilot_wire_schedule_from(&bytes(v))).into()
            }
            Self::PilotWireHoliday => {
                json!(holiday_values::pilot_wire_holiday_from(&bytes(v))?).into()
            }
            Self::WeekSegments => {
                let text = json!(schedule_values::week_segments_from(&bytes(v)));
                Converted {
                    value: Some(text.clone()),
                    // `meta.state.schedule_text = full`
                    extra: Map::from_iter([("schedule_text".to_string(), text)]),
                }
            }
            // `Buffer.from(value, "base64")`: text is decoded, a buffer copied
            Self::Schedules => match v.as_str() {
                Some(text) => schedule_values::schedules_from(&base64_decode(text))?.into(),
                None => schedule_values::schedules_from(&bytes(v))?.into(),
            },
            Self::PowerState(default_mode) => power_mode::power_from(v, default_mode, meta),
            Self::PoweredMode { modes, fallback } => {
                power_mode::mode_from(v, modes, fallback.as_deref())
            }
            Self::SystemModeAndPreset { .. } => system_mode_and_preset_from(v)?.into(),
            Self::SystemModeAndPresetMap(map) => map.from(v)?.into(),
            Self::ErrorOrBatteryLow => Converted {
                value: Some(json!(v.as_f64() == Some(1.0))),
                extra: Map::from_iter([("error".to_string(), v.clone())]),
            },
            Self::HolidayStartStop => json!(holiday_start_stop_from(v)).into(),
            Self::Tv02SystemMode => tv02_system_mode_from(v).into(),
            Self::Tv02FrostProtection => tv02_frost_protection_from(v).into(),
            Self::Tv02Preset => json!(match js::number(v) {
                0.0 => "auto",
                1.0 => "manual",
                // 2 and 3 are holiday
                _ => "holiday",
            })
            .into(),
            Self::TubularMotorDirection => {
                if v.is_number() {
                    lookup_from(&tubular_direction(), v)?.into()
                } else {
                    json!(if v.as_str() == Some("back") {
                        "reversed"
                    } else {
                        "normal"
                    })
                    .into()
                }
            }
        })
    }

    /// `to(value, meta)`: the datapoint value to send; `None` sends nothing (herdsman
    /// `undefined`, "conversion done inside converter").
    pub fn encode(&self, v: &Json, set: &SetMeta) -> Result<Option<ToDevice>> {
        let meta = &set.meta;
        Ok(Some(ToDevice::Value(match self {
            Self::Raw => DpValue::from_json(v)?,
            Self::TrueFalseInvert => DpValue::Bool(!js::truthy(v)),
            Self::Lookup { table, .. } => get_from_lookup(v, table)?.encode(),
            Self::LookupWhen(l) => get_from_lookup(v, l.table(meta.options, meta.device))?.encode(),
            Self::DivideBy(n) => DpValue::Number(js::number(v) * n),
            // `v > max ? max * value : v < min ? min * value : v * value`
            Self::DivideByWithLimits { value, min, max } => {
                let n = js::number(v);
                let limited = if n > *max {
                    *max
                } else if n < *min {
                    *min
                } else {
                    n
                };
                DpValue::Number(limited * value)
            }
            Self::Threshold(t) => DpValue::Raw(t.encode(v, meta)?),
            Self::ThresholdBlocks(alarms) => DpValue::Raw(thresholds::blocks_to(alarms, set)?),
            Self::Breakers(b) => match b.encode(set)? {
                Some(raw) => DpValue::Raw(raw),
                None => return Ok(None),
            },
            Self::Command(kind) => return Ok(command_to(*kind, v, meta)?.map(ToDevice::Value)),
            Self::OnOffWithZeros | Self::OnOffFingerbot => match v.as_str() {
                Some("OFF") => DpValue::Bool(false),
                Some("ON") => DpValue::Bool(true),
                _ => return Ok(None),
            },
            Self::InchingSwitch2 => DpValue::Str(inching_to(v, meta)),
            Self::Scale([a, b, c, d]) => {
                DpValue::Number(map_number_range(js::number(v), *a, *b, *c, *d, 0))
            }
            Self::MultiplyBy(n) => DpValue::Number(js::number(v) / n),
            Self::DivideByFromOnly(_) => DpValue::from_json(v)?,
            Self::TwosComplement { bits, scale } => {
                let scaled = js::number(v) * scale;
                DpValue::Number(if scaled < 0.0 {
                    scaled + f64::from(2u32.pow(*bits))
                } else {
                    scaled
                })
            }
            Self::OnOffNotStrict => DpValue::Bool(v.as_str() == Some("ON")),
            Self::Plus1 => DpValue::Number(js::number(v) - 1.0),
            Self::CoverPosition { inverted } => {
                let n = js::number(v);
                DpValue::Number(if invert_cover(meta) != *inverted {
                    100.0 - n
                } else {
                    n
                })
            }
            Self::LocalTemperatureCalibration { wrap, .. } => {
                let n = js::number(v);
                DpValue::Number(if n < 0.0 { wrap + n } else { n })
            }
            Self::ScheduleDay {
                day,
                transitions,
                range,
            } => {
                let mut data = schedule_to(&js::string(v), *transitions, *range)?;
                data[0] = *day;
                DpValue::Raw(data)
            }
            Self::Zwt198Schedule => DpValue::Raw(zwt198_schedule_to(v, set.message, meta.state)?),
            Self::ScheduleDaySingleDp => {
                DpValue::Raw(schedule_values::single_dp_to(v, meta.state)?)
            }
            Self::Trv602zSchedule { day } => DpValue::Raw(schedule_values::trv602z_to(v, *day)?),
            Self::Trv603wzSchedule => DpValue::Raw(schedule_values::trv603wz_to(v)?),
            Self::Schedules => DpValue::Str(schedule_values::schedules_to(v)?),
            Self::HolidayUnixTs => DpValue::Raw(holiday_values::holiday_unix_to(v)?),
            Self::PowerState(_) => {
                return Ok(Some(ToDevice::Sent(power_mode::power_to(v, set)?)));
            }
            Self::PoweredMode { modes, .. } => {
                return Ok(Some(ToDevice::Sent(power_mode::mode_to(v, modes, set)?)));
            }
            Self::HolidayUnixLe => DpValue::Raw(holiday_values::holiday_unix_le_to(v)?),
            Self::PilotWireSchedule { day } => {
                DpValue::Raw(schedule_values::pilot_wire_schedule_to(v, *day)?)
            }
            Self::PilotWireHoliday => DpValue::Raw(holiday_values::pilot_wire_holiday_to(v)?),
            Self::WeekSegments => match schedule_values::week_segments_to(v)? {
                Some(raw) => DpValue::Raw(raw),
                None => return Ok(None),
            },
            Self::SystemModeAndPreset { to_preset } => {
                let table: &[(&str, u8)] = if *to_preset {
                    &[("auto", 0), ("manual", 1), ("off", 2), ("on", 3)]
                } else {
                    &[("auto", 1), ("off", 2), ("heat", 3)]
                };
                DpValue::Enum(*get_from_lookup(v, table)?)
            }
            Self::SystemModeAndPresetMap(map) => get_from_lookup(v, &map.to)?.encode(),
            Self::Tv02Preset => DpValue::Enum(match v.as_str() {
                Some("auto") => 0,
                Some("manual") => 1,
                // https://github.com/Koenkk/zigbee2mqtt/issues/20486
                Some("holiday")
                    if meta.device.manuf_name.as_deref() == Some("_TZE200_mudxchsu") =>
                {
                    2
                }
                Some("holiday") => 3,
                _ => bail!("Unsupported preset '{}'", js::string(v)),
            }),
            Self::Tv02SystemMode => match tv02_system_mode_to(set.message) {
                Some(v) => v,
                None => return Ok(None),
            },
            Self::Tv02FrostProtection => tv02_frost_protection_to(v),
            Self::HolidayStartStop => DpValue::Str(holiday_start_stop_to(v)?),
            Self::SetLimit => {
                if !js::truthy(v) {
                    bail!("Limit cannot be unset, use factory_reset");
                }
                DpValue::from_json(v)?
            }
            Self::TubularMotorDirection => get_from_lookup(v, &tubular_direction())?.encode(),
            Self::Utf16BeHex => DpValue::Str(
                js::string(v)
                    .trim()
                    .encode_utf16()
                    .map(|u| format!("{u:04x}"))
                    .collect(),
            ),
            Self::HexUtf8 { truncate } => DpValue::Str(text::hex_utf8_encode(v, *truncate)),
            Self::Utf8Bytes(limit) => DpValue::Raw(text::utf8_bytes_encode(v, *limit)),
            // `Buffer.from(String(v), "utf8").toString("latin1")`: a character per byte
            Self::Utf8String => DpValue::Str(js::string(v).bytes().map(char::from).collect()),
            Self::CharCodes(limit) => DpValue::Raw(text::char_codes_encode(v, *limit)),
            Self::Split { to: Some(to), .. } => return to.encode(v, set),
            Self::Script(f) => match f.call_value_to(v, set)? {
                ScriptTo::Value(v) => DpValue::from_json(&v)?,
                ScriptTo::Nothing => return Ok(None),
                ScriptTo::Actions(actions) => return Ok(Some(ToDevice::Sent(actions))),
            },
            _ => bail!("No datapoint converter to set"),
        })))
    }
}

/// The bytes of a raw datapoint value.
fn bytes(v: &Json) -> Vec<u8> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|b| b.as_u64().and_then(|b| u8::try_from(b).ok()))
                .collect()
        })
        .unwrap_or_default()
}

/// `valueConverterBasic.lookup(map).from`
fn lookup_from(table: &[(String, LookupValue)], v: &Json) -> Result<Json> {
    match table.iter().find(|(_, t)| t.matches(v)) {
        Some((k, _)) => Ok(json!(k)),
        None => {
            let allowed: Vec<String> = table.iter().map(|(_, t)| t.display()).collect();
            bail!(
                "Value '{v}' is not allowed, expected one of {}",
                allowed.join(",")
            )
        }
    }
}

/// `to` of the write-only datapoints.
fn command_to(kind: CommandKind, v: &Json, meta: &Meta) -> Result<Option<DpValue>> {
    Ok(match kind {
        CommandKind::Reset => (v.as_str() == Some("RESET")).then_some(DpValue::Bool(false)),
        CommandKind::Dismiss => (v.as_str() == Some("DISMISS")).then_some(DpValue::Enum(0)),
        CommandKind::Refresh => Some(DpValue::Bool(v.as_str() == Some("refresh"))),
        CommandKind::AutoAdjustment => Some(DpValue::Bool(v.as_str() == Some("START"))),
        CommandKind::EnergyBalanceAdd => Some(DpValue::Number(js::number(v) * 100.0)),
        CommandKind::SwitchStates => match (v.as_str(), meta.state.get_str("state")) {
            (Some("SWITCH"), Some("ON")) => Some(DpValue::Bool(false)),
            (Some("SWITCH"), Some("OFF")) => Some(DpValue::Bool(true)),
            _ => None,
        },
    })
}

/// `phaseVariant1` (bytes 11..14), `phaseVariant2` (2 byte voltage, current and power) and
/// `phaseVariant3` (2 byte voltage, 3 byte current and power), big endian.
fn phase_variant(n: u8, b: &[u8]) -> Json {
    let at = |i: usize| f64::from(b.get(i).copied().unwrap_or(0));
    match n {
        1 => json!({
            "voltage": number_json((at(14) + at(13) * 256.0) / 10.0),
            "current": number_json((at(12) + at(11) * 256.0) / 1000.0),
        }),
        2 => json!({
            "voltage": number_json((at(1) + at(0) * 256.0) / 10.0),
            "current": number_json((at(4) + at(3) * 256.0) / 1000.0),
            "power": number_json(at(7) + at(6) * 256.0),
        }),
        _ => json!({
            "voltage": number_json((at(0) * 256.0 + at(1)) / 10.0),
            "current": number_json((at(2) * 65536.0 + at(3) * 256.0 + at(4)) / 1000.0),
            "power": number_json(at(5) * 65536.0 + at(6) * 256.0 + at(7)),
        }),
    }
}

/// The lookup of `tubularMotorDirection`.
fn tubular_direction() -> Vec<(String, LookupValue)> {
    vec![
        ("normal".into(), LookupValue::Enum(0)),
        ("reversed".into(), LookupValue::Enum(1)),
    ]
}
