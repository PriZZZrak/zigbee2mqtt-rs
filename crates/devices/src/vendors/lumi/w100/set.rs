//! `/set` of the W100's thermostat: `w100_pmtsd` and `w100_mode`.

use anyhow::{Result, bail};
use serde_json::{Value as Json, json};

use super::super::MANUFACTURER_CODE;
use super::super::helpers::{lumi_read, set_meta};
use super::frames::{
    Pmtsd, subscribe, tlv_enum, tlv_temperature, write_legacy_mode, write_thermostat,
};
use super::{
    FAN_VALUES, MODE_VALUES, allowed_fan_modes, allowed_modes, forced_protocol, is_ha, known_state,
    number_json, setpoint_range, setpoint_step,
};
use crate::utils::{assert_object, get_from_lookup, to_number};
use crate::{
    Action, ContinuationCx, Fields, Meta, Payload, PayloadExt, ReadThen, SetResult, ToZigbee,
    ZclAction, precision_round,
};
use protocol::js;
use protocol::zcl::dt;

/// The ZCL status of an attribute the firmware doesn't have.
const UNSUPPORTED_ATTRIBUTE: u8 = 0x86;

/// The values one key changes: in PMTSD, and as 0x0174 writes it (`None`: it can't), with the
/// rounded setpoint.
struct Change {
    pmtsd: Pmtsd,
    tlv: Option<Vec<u8>>,
    setpoint: Option<f64>,
}

impl Change {
    fn of(key: &str, value: &Json, meta: &Meta) -> Result<Self> {
        let mut pmtsd = Pmtsd::current(meta);
        let (mut tlv, mut setpoint) = (None, None);
        match key {
            "system_mode" => {
                let Some(mode) = allowed(value, &allowed_modes(meta.options)) else {
                    let value = js::string(value);
                    bail!(
                        "Aqara W100: system_mode '{value}' is not allowed by the system_modes option"
                    );
                };
                tlv = Some(tlv_enum(1, *get_from_lookup(value, &MODE_VALUES)?));
                pmtsd.set_mode(mode);
            }
            "fan_mode" => {
                let Some(mode) = allowed(value, &allowed_fan_modes(meta.options)) else {
                    let value = js::string(value);
                    bail!("Aqara W100: fan_mode '{value}' is not allowed by the fan_modes option");
                };
                tlv = Some(tlv_enum(3, *get_from_lookup(value, &FAN_VALUES)?));
                pmtsd.set_fan_mode(mode);
            }
            "occupied_heating_setpoint" => {
                let requested = to_number(value, Some(key))?;
                let (min, max) = setpoint_range(meta.options);
                if requested < min || requested > max {
                    let [min, max] = [min, max].map(js::number_to_string);
                    bail!("occupied_heating_setpoint must be between {min} and {max}");
                }
                let step = setpoint_step(meta.options);
                let rounded = precision_round(js::math_round(requested / step) * step, 1);
                tlv = Some(tlv_temperature(2, rounded));
                setpoint = Some(rounded);
                // PMTSD only supports whole degrees
                pmtsd.0[Pmtsd::T] = js::math_round(requested);
            }
            "unused" => pmtsd.0[Pmtsd::D] = to_number(value, Some(key))?,
            _ => {
                let values = assert_object(value, Some(key))?;
                for (key, value) in values {
                    let mut letters = key.chars();
                    let letter = letters.next().filter(char::is_ascii_uppercase);
                    if let (Some(i), None) = (letter.and_then(Pmtsd::index), letters.next()) {
                        pmtsd.0[i] = js::number(value);
                    }
                }
            }
        }
        Ok(Self {
            pmtsd,
            tlv,
            setpoint,
        })
    }
}

fn allowed(value: &Json, modes: &[&'static str]) -> Option<&'static str> {
    modes.iter().copied().find(|m| value == m)
}

/// The `convertSet` of `w100_pmtsd`, when it runs: it builds on the values of the command
/// before, kept in the device's meta.
fn set_value(key: &str, value: &Json, meta: &Meta) -> Result<SetResult> {
    let on = meta.state.get_str("thermostat_mode") == Some("ON");
    if !on && key != "unused" && key != "pmtsd_to_w100" {
        tracing::warn!("Aqara W100: Ignoring {key} command - thermostat_mode is not ON");
        return Ok(SetResult::default());
    }
    let change = Change::of(key, value, meta)?;
    if is_ha(meta.device, meta.options) {
        let Some(tlv) = change.tlv else {
            bail!("Aqara W100: '{key}' is not supported by this firmware");
        };
        // only write the changed value, the W100 keeps a setpoint per mode
        let state = change.setpoint.map_or_else(|| value.clone(), number_json);
        return Ok(SetResult {
            actions: vec![write_thermostat(&tlv)],
            state: Payload::from_iter([(key.to_string(), state)]),
        });
    }
    Ok(SetResult {
        actions: change.pmtsd.send(),
        state: change.pmtsd.state(),
    })
}

/// `lumi.toZigbee.w100_pmtsd`
pub fn tz_pmtsd() -> ToZigbee {
    ToZigbee::new([
        "system_mode",
        "occupied_heating_setpoint",
        "fan_mode",
        "unused",
        "pmtsd_to_w100",
    ])
    .on_set(|key, value, _| {
        let (key, value) = (key.to_string(), value.clone());
        let then = ReadThen::with_cx(None, move |cx| set_value(&key, &value, cx.meta));
        Ok(SetResult {
            actions: vec![then.into()],
            state: Payload::new(),
        })
    })
    .on_get(|_, _| Ok(vec![lumi_read(0xfff2)]))
}

/// `w100DetectHa`, then the rest: older firmware doesn't support 0x0175 and uses PMTSD.
pub(super) fn detect_ha(
    then: impl Fn(bool, &ContinuationCx) -> Result<SetResult> + Send + Sync + 'static,
) -> ReadThen {
    let read = ZclAction::read("manuSpecificLumi", ["373"]).manufacturer(MANUFACTURER_CODE);
    ReadThen::with_cx(Some(read), move |cx| match cx.error {
        None => then(true, cx),
        Some(_) if cx.status == Some(UNSUPPORTED_ATTRIBUTE) => then(false, cx),
        Some(e) => bail!("{e}"),
    })
    .optional()
}

/// The `convertSet` of `w100_mode` once the protocol is known.
fn switch_mode(value: &Json, ha: bool, meta: &Meta, options: &Payload) -> SetResult {
    let on = value == "ON";
    let mut actions = if ha && on {
        subscribe(meta, options)
    } else {
        // also unsubscribe PMTSD on newer firmware, the subscription survives the update
        let mut actions = vec![write_legacy_mode(meta.device.ieee_addr, on)];
        if ha {
            // data without any valid tag unsubscribes
            actions.push(write_thermostat(&[0x00, dt::BOOL, 0x00]));
        }
        actions
    };
    // only set for firmware with 0x0174, used to subscribe again after a reboot
    let ha_mode = if ha { value.clone() } else { Json::Null };
    actions.push(set_meta("w100HaMode", ha_mode));
    // kept when reconfiguring (e.g. after an OTA update)
    actions.push(set_meta("w100ThermostatMode", value.clone()));
    let mut state = known_state(meta.state);
    state.set("thermostat_mode", value.clone());
    SetResult { actions, state }
}

/// `lumi.toZigbee.w100_mode`
pub fn tz_mode() -> ToZigbee {
    ToZigbee::new(["thermostat_mode"])
        .on_set(|_, value, set| {
            let value = value.clone();
            let then = match forced_protocol(set.meta.options) {
                Some(ha) => ReadThen::with_cx(None, move |cx| {
                    Ok(switch_mode(&value, ha, cx.meta, cx.meta.options))
                }),
                None => {
                    detect_ha(move |ha, cx| Ok(switch_mode(&value, ha, cx.meta, cx.meta.options)))
                }
            };
            Ok(SetResult {
                actions: vec![then.into()],
                state: Payload::new(),
            })
        })
        .on_get(|_, _| Ok(vec![lumi_read(0x0172)]))
}

/// The definition's configure: the thermostat is switched off unless the user switched it on.
/// herdsman calls the `/set` converter without options and ignores that it fails.
pub fn configure_mode() -> Action {
    Action::for_device(|device, _, _| {
        if device.meta.get("w100ThermostatMode") == Some(&json!("ON")) {
            return vec![];
        }
        let off = detect_ha(|ha, cx| {
            let mut off = switch_mode(&json!("OFF"), ha, cx.meta, &Payload::new());
            // `configure` publishes nothing
            off.state.clear();
            Ok(off)
        });
        vec![Action::Optional(Box::new(off.into()))]
    })
}
