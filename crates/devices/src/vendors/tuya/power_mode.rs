//! Thermostats that report their power (datapoint 1) and their mode (datapoint 2) apart, which
//! herdsman's definitions (BAC-002-ALZB, TYBAC-006, ST001, E40, EONE, ..) join into one
//! `system_mode` with the same two inline converters: off is the power, any other mode turns the
//! power on first. The mode the device reports is kept in the state as `system_mode_device`.

use anyhow::Result;
use serde_json::{Map, Value as Json, json};

use super::datapoints::{SendCommand, send_datapoint_with};
use super::dp_type;
use super::value_converters::Converted;
use crate::utils::get_from_lookup;
use crate::{Action, Meta, PayloadExt, SetMeta};
use protocol::js;
use protocol::types::OnOff;

const POWER_DP: u8 = 1;
const MODE_DP: u8 = 2;

/// `options.<name> === true`
fn option(meta: &Meta, name: &str) -> bool {
    meta.options.get(name) == Some(&Json::Bool(true))
}

/// `await tuya.sendDataPoint*(endpoint, dp, value, "dataRequest", 1)`
fn send(dp: u8, datatype: u8, value: &Json) -> Result<Action> {
    send_datapoint_with(dp, datatype, value, SendCommand::DataRequest, Some(1))
}

/// The power's `from`: sets `system_mode`; the power itself is published as `state` only with
/// the `expose_device_state` option.
pub(super) fn power_from(v: &Json, default_mode: &str, meta: &Meta) -> Converted {
    let on = v.as_bool() == Some(true);
    let system_mode = match meta.state.get("system_mode_device") {
        _ if !on => json!("off"),
        Some(mode) if !mode.is_null() => mode.clone(),
        _ => json!(default_mode),
    };
    Converted {
        value: option(meta, "expose_device_state").then(|| OnOff::from(on).into()),
        extra: Map::from_iter([("system_mode".to_string(), system_mode)]),
    }
}

/// The power's `to`: nothing is sent without the `expose_device_state` option.
pub(super) fn power_to(v: &Json, set: &SetMeta) -> Result<Vec<Action>> {
    if !option(&set.meta, "expose_device_state") {
        return Ok(vec![]);
    }
    let on = get_from_lookup(v, &[("on", true), ("off", false)])?;
    Ok(vec![send(POWER_DP, dp_type::BOOL, &json!(on))?])
}

/// The mode's `from`: `modes[v]`, else `fallback`.
pub(super) fn mode_from(v: &Json, modes: &[String], fallback: Option<&str>) -> Converted {
    let mode = v
        .as_u64()
        .and_then(|i| modes.get(usize::try_from(i).ok()?))
        .map(String::as_str);
    let mut extra = Map::new();
    extra.set("system_mode_device", json!(mode));
    Converted {
        value: mode.or(fallback).map(|m| json!(m)),
        extra,
    }
}

/// The mode's `to`. A device with the `wake_before_power_transition` option gets its power on
/// 120 ms before it is turned off, or on again.
pub(super) fn mode_to(v: &Json, modes: &[String], set: &SetMeta) -> Result<Vec<Action>> {
    let on = v.as_str() != Some("off");
    let is_off = set.meta.state.get("system_mode") == Some(&json!("off"));
    let mut actions = vec![];
    if option(&set.meta, "wake_before_power_transition") && (!on || is_off) {
        actions.extend([
            send(POWER_DP, dp_type::BOOL, &json!(true))?,
            Action::Wait { ms: 120 },
        ]);
    }
    actions.push(send(POWER_DP, dp_type::BOOL, &json!(on))?);
    if let Some(i) = modes.iter().position(|m| v.as_str() == Some(m)) {
        #[expect(clippy::cast_precision_loss, reason = "an index of a few modes")]
        let mode = js::number_json(i as f64);
        actions.push(send(MODE_DP, dp_type::ENUM, &mode)?);
    }
    Ok(actions)
}
