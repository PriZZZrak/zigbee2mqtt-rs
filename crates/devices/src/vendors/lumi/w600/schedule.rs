//! `w600Schedule()`: whether the weekly schedule runs.

use std::sync::Arc;

use serde_json::{Value as Json, json};

use super::super::helpers::lumi_read;
use super::{
    LUMI, Suppression, attr, heating_enabled, is_one, required_binary, safe_read, system_mode,
    write_hold, write_lumi,
};
use crate::converters::fz;
use crate::{Extend, Meta, Payload, PayloadExt, REPORT, SetMeta, SetResult, ToZigbee, ZclMessage};

fn state(enabled: bool) -> Payload {
    Payload::from_iter([("schedule".into(), json!(if enabled { "ON" } else { "OFF" }))])
}

fn convert(msg: &ZclMessage, meta: &Meta) -> Option<Payload> {
    let enabled = is_one(msg, attr::SCHEDULE)?;
    let heating = is_one(msg, attr::SYSTEM_MODE).or_else(|| heating_enabled(meta.state));
    Some(state(enabled && heating != Some(false)))
}

fn set(key: &str, value: &Json, set: &SetMeta) -> anyhow::Result<SetResult> {
    set.assert_endpoint()?;
    let enabled = required_binary(value, key)?;
    let mut state = state(enabled);
    let write = write_lumi(attr::SCHEDULE, enabled.into());
    let actions = if enabled {
        vec![write]
    } else {
        state.set("override_active", false);
        vec![Suppression::action(false), write_hold(false).into(), write]
    };
    if let Some(mode) = system_mode(heating_enabled(set.meta.state), Some(enabled)) {
        state.set("system_mode", mode);
    }
    Ok(SetResult { actions, state })
}

pub fn schedule() -> Extend {
    Extend {
        from_zigbee: vec![fz(LUMI, REPORT, vec![], Arc::new(convert))],
        to_zigbee: vec![
            ToZigbee::new(["schedule"])
                .on_set(set)
                .get_actions(vec![lumi_read(attr::SCHEDULE)]),
        ],
        configure: vec![safe_read(&[attr::SCHEDULE])],
        ..Default::default()
    }
}
