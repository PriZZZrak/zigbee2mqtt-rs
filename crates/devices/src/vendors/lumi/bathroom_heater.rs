//! `lumiBathroomHeaterT1()` (ZNYB01LM): the heater's state packed in one uint64 attribute
//! (target temperature, current temperature, power and mode, fan and swing; a field of ones is
//! unknown, and left alone in a write), and its settings.

use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value as Json, json};

use super::helpers::{lumi, lumi_read};
use crate::converters::fz;
use crate::exposes::{Expose, access};
use crate::utils::{assert_number, assert_string};
use crate::{
    Action, Extend, Fields, FromZigbee, MessageType, Payload, PayloadExt, ReadThen, SetMeta,
    SetResult, ToZigbee, ZclAction, number_json,
};
use protocol::js;
use protocol::types::OnOff;
use protocol::zcl::dt;

const PACKED_STATE: u16 = 0x024f;
const MUTE_PROMPT_TONE: u16 = 0x0256;
const MUTE_PROMPT_TIME: u16 = 0x0257;
const CONSTANT_TEMPERATURE_MODE: u16 = 0x02be;
const NIGHT_LIGHT: u16 = 0x0518;

const SWING_ON: u64 = 0x0c;
const SWING_OFF: u64 = 0x0d;

/// Operating mode, its number, the `system_mode` it is published as.
const MODES: [(&str, u64, &str); 4] = [
    ("warm", 0, "heat"),
    ("dry", 3, "dry"),
    ("fan_only", 4, "fan_only"),
    ("exhaust", 5, "fan_only"),
];

/// Fan mode, its number, the low 16 bits written with it.
const FANS: [(&str, u64, u64); 3] = [
    ("low", 0, 0xfffd),
    ("medium", 1, 0xfffe),
    ("high", 2, 0xffff),
];

/// `parseYubaEnabled`
fn enabled(key: &str, value: &Json) -> Result<OnOff> {
    match js::string(value).to_lowercase().as_str() {
        "1" | "on" | "true" => Ok(OnOff::On),
        "0" | "off" | "false" => Ok(OnOff::Off),
        _ => bail!("{key} must be ON or OFF"),
    }
}

/// `parseYubaClockTime`: `HH:MM` as minutes.
fn clock_time(key: &str, value: &Json) -> Result<u32> {
    let text = js::string(value);
    let minutes = || {
        let [
            h1 @ b'0'..=b'9',
            h2 @ b'0'..=b'9',
            b':',
            m1 @ b'0'..=b'5',
            m2 @ b'0'..=b'9',
        ] = text.as_bytes()
        else {
            return None;
        };
        let number = |tens: u8, units: u8| u32::from(tens - b'0') * 10 + u32::from(units - b'0');
        let hour = number(*h1, *h2);
        (hour < 24).then(|| hour * 60 + number(*m1, *m2))
    };
    minutes().ok_or_else(|| anyhow!("{key} must use HH:MM in 24-hour format"))
}

/// `formatYubaClockTime`
fn format_clock_time(minutes: u32) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// `getYubaHeartbeatPackedState`: the packed state in a heartbeat (attribute 247).
fn heartbeat_state(value: &Json) -> Option<u64> {
    let bytes: Vec<u8> = serde_json::from_value(value.clone()).ok()?;
    let at = bytes.windows(10).find(|w| w[..2] == [0x78, dt::UINT64])?;
    Some(u64::from_le_bytes(at[2..].try_into().ok()?))
}

/// `decodeYubaPackedState`
fn decode(packed: u64, p: &mut Payload) {
    let field = |shift: u32, mask: u64| Some((packed >> shift) & mask).filter(|v| *v != mask);
    #[expect(clippy::cast_precision_loss, reason = "16 bits")]
    let celsius = |v: u64| number_json(v as f64 / 100.0);
    if let Some(v) = field(48, 0xffff) {
        p.set("current_heating_setpoint", celsius(v));
    }
    if let Some(v) = field(32, 0xffff) {
        p.set("local_temperature", celsius(v));
    }
    if let Some(control) = field(24, 0xff) {
        let powered = control >> 4 == 1;
        p.set("heater_power", powered);
        let mode = MODES.iter().find(|(_, n, _)| *n == control & 0x0f);
        if !powered {
            p.set("operating_mode", "off");
            p.set("system_mode", "off");
            p.set("running_state", "idle");
            p.set("swing_mode", "off");
        } else if let Some((mode, _, system_mode)) = mode {
            p.set("operating_mode", *mode);
            p.set("system_mode", *system_mode);
            let running = if *mode == "warm" { "heat" } else { "fan_only" };
            p.set("running_state", running);
        }
    }
    if let Some(fan) = field(16, 0xff) {
        if let Some((mode, ..)) = FANS.iter().find(|(_, n, _)| *n == fan >> 4) {
            p.set("fan_mode", *mode);
        }
        match fan & 0x0f {
            SWING_ON => p.set("swing_mode", "on"),
            SWING_OFF => p.set("swing_mode", "off"),
            _ => {}
        }
    }
}

/// The messages of the heater's attributes.
fn from_zigbee() -> FromZigbee {
    fz(
        "manuSpecificLumi",
        [MessageType::AttributeReport, MessageType::ReadResponse],
        vec![],
        Arc::new(|msg, _| {
            let value = |attribute: u16| msg.data.get(&attribute.to_string());
            let on = |v: &Json| OnOff::from(js::number(v) == 1.0);
            let mut p = Payload::new();
            if let Some(v) = value(CONSTANT_TEMPERATURE_MODE) {
                p.set("constant_temperature_mode", on(v));
            }
            if let Some(v) = value(MUTE_PROMPT_TONE) {
                p.set("mute_prompt_tone", on(v));
            }
            if let Some(v) = value(MUTE_PROMPT_TIME) {
                let schedule = js::to_uint32(js::number(v));
                let (start, end) = (schedule & 0xffff, schedule >> 16);
                if start < 1440 && end < 1440 {
                    p.set("mute_prompt_start_time", format_clock_time(start));
                    p.set("mute_prompt_end_time", format_clock_time(end));
                }
            }
            if let Some(v) = value(NIGHT_LIGHT) {
                let on = js::to_int32(js::number(v)) & 1 == 0;
                p.set("night_light_mode", OnOff::from(on));
            }
            let packed = match value(PACKED_STATE) {
                Some(v) => v.as_u64(),
                None => value(0x00f7).and_then(heartbeat_state),
            };
            if let Some(packed) = packed {
                decode(packed, &mut p);
            }
            Some(p)
        }),
    )
}

/// `writeYubaAttribute`
fn write(attribute: u16, data_type: u8, value: impl Into<Json>) -> Action {
    let attributes = vec![(attribute.to_string(), Some(data_type), value.into())];
    lumi(ZclAction::write("manuSpecificLumi", attributes).disable_default_response(true))
}

fn write_state(packed: u64) -> Action {
    write(PACKED_STATE, dt::UINT64, packed)
}

fn done(action: Action, key: &str, value: impl Into<Json>) -> SetResult {
    SetResult {
        actions: vec![action],
        state: Payload::from_iter([(key.to_string(), value.into())]),
    }
}

/// `readYubaAttributeValue`, then the rest of the converter with the value.
fn with_value(
    attribute: u16,
    meta: &SetMeta,
    then: impl Fn(&Json, &SetMeta) -> Result<SetResult> + Send + Sync + 'static,
) -> SetResult {
    let read = ZclAction::read("manuSpecificLumi", [attribute.to_string()])
        .manufacturer(super::MANUFACTURER_CODE);
    let then = ReadThen::for_set(meta, read, move |values, meta| {
        let value = values.get(&attribute.to_string()).with_context(|| {
            format!("Aqara Bathroom Heater T1 did not return attribute 0x{attribute:x}")
        })?;
        then(value, meta)
    });
    SetResult {
        actions: vec![then.into()],
        state: Payload::new(),
    }
}

fn fan_field(packed: &Json) -> Option<u64> {
    packed.as_u64().map(|p| (p >> 16) & 0xff)
}

/// `getYubaSwingRaw`
fn current_swing(packed: &Json, state: &Payload) -> Result<u64> {
    let read = fan_field(packed).map(|f| f & 0x0f);
    if let Some(swing @ (SWING_ON | SWING_OFF)) = read {
        return Ok(swing);
    }
    match state.get_str("swing_mode") {
        Some("on") => Ok(SWING_ON),
        Some("off") => Ok(SWING_OFF),
        _ => bail!("Cannot set fan_mode until swing_mode is known"),
    }
}

/// `getYubaFanMode`
fn current_fan(packed: &Json, state: &Payload) -> Result<&'static (&'static str, u64, u64)> {
    let read = fan_field(packed).map(|f| f >> 4);
    let known = state.get_str("fan_mode");
    (FANS.iter().find(|(_, n, _)| Some(*n) == read))
        .or_else(|| FANS.iter().find(|(name, ..)| Some(*name) == known))
        .context("Cannot set swing_mode until fan_mode is known")
}

/// The write of a fan mode and swing, everything else left alone.
fn write_fan((_, fan, state): &(&str, u64, u64), swing: u64) -> Action {
    write_state(0xffff_ffff_ff00_0000 | (((fan << 4) | swing) << 16) | state)
}

/// `setOperatingMode`
fn write_mode(mode: &str) -> Result<Action> {
    if mode == "off" {
        return Ok(write_state(0xffff_ffff_0fff_fffc));
    }
    let (_, number, _) = (MODES.iter())
        .find(|(name, ..)| *name == mode)
        .with_context(|| format!("Unsupported operating_mode: {mode}"))?;
    Ok(write_state(0xffff_ffff_00ff_ffff | ((0x10 | number) << 24)))
}

fn set_setpoint(key: &str, value: &Json, _: &SetMeta) -> Result<SetResult> {
    let celsius = assert_number(value, Some(key))?;
    if !(16.0..=45.0).contains(&celsius) {
        bail!("current_heating_setpoint must be between 16 and 45");
    }
    let encoded = u64::from(js::to_uint32(js::math_round(celsius * 100.0)));
    let packed = (encoded << 48) | 0x0000_ffff_ffff_ffff;
    Ok(done(write_state(packed), key, value.clone()))
}

fn set_operating_mode(key: &str, value: &Json, _: &SetMeta) -> Result<SetResult> {
    let mode = assert_string(value, Some(key))?;
    Ok(done(write_mode(mode)?, key, mode))
}

fn set_system_mode(key: &str, value: &Json, _: &SetMeta) -> Result<SetResult> {
    let system_mode = assert_string(value, Some(key))?;
    let mode = match system_mode {
        "off" => "off",
        "heat" => "warm",
        "dry" => "dry",
        "fan_only" => "fan_only",
        _ => bail!("Unsupported system_mode: {system_mode}"),
    };
    Ok(done(write_mode(mode)?, key, system_mode))
}

fn set_fan_mode(key: &str, value: &Json, meta: &SetMeta) -> Result<SetResult> {
    let name = assert_string(value, Some(key))?;
    let fan = (FANS.iter())
        .find(|(n, ..)| *n == name)
        .with_context(|| format!("Unsupported fan_mode: {name}"))?;
    Ok(with_value(PACKED_STATE, meta, move |packed, meta| {
        let swing = current_swing(packed, meta.meta.state)?;
        Ok(done(write_fan(fan, swing), "fan_mode", fan.0))
    }))
}

fn set_swing_mode(key: &str, value: &Json, meta: &SetMeta) -> Result<SetResult> {
    let (name, swing) = match assert_string(value, Some(key))? {
        "on" => ("on", SWING_ON),
        "off" => ("off", SWING_OFF),
        other => bail!("Unsupported swing_mode: {other}"),
    };
    Ok(with_value(PACKED_STATE, meta, move |packed, meta| {
        let fan = current_fan(packed, meta.meta.state)?;
        Ok(done(write_fan(fan, swing), "swing_mode", name))
    }))
}

fn set_night_light(key: &str, value: &Json, meta: &SetMeta) -> Result<SetResult> {
    let on = enabled(key, value)?;
    Ok(with_value(NIGHT_LIGHT, meta, move |current, _| {
        let current = js::to_int32(js::number(current));
        let next = if on == OnOff::On {
            current & !1
        } else {
            current | 1
        };
        let write = write(NIGHT_LIGHT, dt::UINT32, next);
        Ok(done(write, "night_light_mode", on))
    }))
}

fn set_mute_time(key: &str, value: &Json, meta: &SetMeta) -> Result<SetResult> {
    let (key, value) = (key.to_string(), value.clone());
    Ok(with_value(MUTE_PROMPT_TIME, meta, move |current, _| {
        let current = js::to_uint32(js::number(current));
        // herdsman checks the value after the read
        let minutes = clock_time(&key, &value)?;
        let schedule = if key == "mute_prompt_start_time" {
            (current & 0xffff_0000) | minutes
        } else {
            (minutes << 16) | (current & 0xffff)
        };
        let write = write(MUTE_PROMPT_TIME, dt::UINT32, schedule);
        Ok(done(write, &key, format_clock_time(minutes)))
    }))
}

/// An `"ON"` / `"OFF"` setting stored as 1 / 0.
fn tz_switch(key: &'static str, attribute: u16) -> ToZigbee {
    ToZigbee::new([key])
        .on_set(move |key, value, _| {
            let on = enabled(key, value)?;
            let write = write(attribute, dt::UINT8, u8::from(on == OnOff::On));
            Ok(done(write, key, on))
        })
        .on_get(move |_, _| Ok(vec![lumi_read(attribute)]))
}

fn to_zigbee() -> Vec<ToZigbee> {
    let get_state = |tz: ToZigbee| tz.on_get(|_, _| Ok(vec![lumi_read(PACKED_STATE)]));
    vec![
        get_state(ToZigbee::new(["current_heating_setpoint"]).on_set(set_setpoint)),
        get_state(ToZigbee::new(["operating_mode"]).on_set(set_operating_mode)),
        get_state(ToZigbee::new(["system_mode"]).on_set(set_system_mode)),
        get_state(ToZigbee::new(["fan_mode"]).on_set(set_fan_mode)),
        get_state(ToZigbee::new(["swing_mode"]).on_set(set_swing_mode)),
        get_state(ToZigbee::new(["heater_power"])),
        ToZigbee::new(["night_light_mode"])
            .on_set(set_night_light)
            .on_get(|_, _| Ok(vec![lumi_read(NIGHT_LIGHT)])),
        tz_switch("mute_prompt_tone", MUTE_PROMPT_TONE),
        ToZigbee::new(["mute_prompt_start_time", "mute_prompt_end_time"])
            .on_set(set_mute_time)
            .on_get(|_, _| Ok(vec![lumi_read(MUTE_PROMPT_TIME)])),
        tz_switch("constant_temperature_mode", CONSTANT_TEMPERATURE_MODE),
        get_state(ToZigbee::new(["local_temperature"])),
    ]
}

fn exposes() -> Vec<Expose> {
    let names = |names: &[&str]| names.iter().map(ToString::to_string).collect::<Vec<_>>();
    let on_off = |name: &str, description: &str| {
        Expose::on_off(name, access::ALL)
            .with_description(description)
            .with_category("config")
    };
    let time = |name: &str, description: &str| {
        Expose::text(name, access::ALL)
            .with_description(description)
            .with_category("config")
    };
    let modes = std::iter::once("off").chain(MODES.iter().map(|(name, ..)| *name));
    vec![
        Expose::climate()
            .with_local_temperature(
                access::STATE_GET,
                "Current temperature measured on the device",
            )
            .with_setpoint("current_heating_setpoint", 16.0, 45.0, 1.0, access::ALL)
            .with_climate_enum_default("system_mode", &names(&["off", "heat", "dry", "fan_only"]))
            .with_climate_enum(
                "running_state",
                &names(&["idle", "heat", "fan_only"]),
                access::STATE,
                "The current running state",
            )
            .with_climate_enum_default("fan_mode", &names(&["low", "medium", "high"]))
            .with_climate_enum_default("swing_mode", &names(&["off", "on"]))
            .with_description("Aqara bathroom heater climate controls"),
        Expose::binary("heater_power", access::STATE_GET, json!(true), json!(false))
            .with_description("Bathroom heater power"),
        Expose::enumeration(
            "operating_mode",
            access::ALL,
            modes.map(Json::from).collect(),
        )
        .with_description("Bathroom heater operating mode"),
        on_off("night_light_mode", "Enable scheduled night-light mode"),
        on_off("mute_prompt_tone", "Mute device operation prompt tones"),
        time(
            "mute_prompt_start_time",
            "Prompt-tone mute start time in HH:MM format",
        ),
        time(
            "mute_prompt_end_time",
            "Prompt-tone mute end time in HH:MM format",
        ),
        on_off(
            "constant_temperature_mode",
            "Automatically regulate warm-air speed at the target temperature",
        ),
    ]
}

/// `lumiBathroomHeaterT1()`
pub fn bathroom_heater_t1() -> Extend {
    let read = [
        PACKED_STATE,
        MUTE_PROMPT_TONE,
        MUTE_PROMPT_TIME,
        CONSTANT_TEMPERATURE_MODE,
        NIGHT_LIGHT,
    ];
    let read = ZclAction::read("manuSpecificLumi", read.map(|a| a.to_string())).endpoint(1);
    Extend {
        exposes: exposes(),
        from_zigbee: vec![from_zigbee()],
        to_zigbee: to_zigbee(),
        configure: vec![Action::Optional(Box::new(lumi(read)))],
        ..Default::default()
    }
}
