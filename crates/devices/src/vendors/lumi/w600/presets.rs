//! `w600PresetTemperatureTable()`: the temperatures of the presets, which the thermostat has in
//! one attribute, so setting one writes all of them.

use std::sync::Arc;

use anyhow::{Result, anyhow, bail};
use serde_json::{Value as Json, json};

use super::super::helpers::{lumi_read, lumi_write};
use super::{LUMI, PRESETS, attr, bytes, finite_number, safe_read};
use crate::converters::fz;
use crate::exposes::{Expose, access};
use crate::{
    Action, Extend, Meta, Payload, PayloadExt, REPORT, SetMeta, SetResult, ToZigbee, ZclMessage,
    number_json,
};
use protocol::js;
use protocol::zcl::dt;

/// The properties of [`PRESETS`], in their order.
const PROPERTIES: [&str; 5] = [
    "preset_home_temperature",
    "preset_away_temperature",
    "preset_sleep_temperature",
    "preset_vacation_temperature",
    "preset_wind_down_temperature",
];

/// Hundredths of a degree of each preset known.
type Table = [Option<f64>; 5];

/// The table last received or written (`w600PresetTemperatureTable`).
const STORE: &str = "w600PresetTemperatureTable";

/// `getCachedW600PresetTemperatureTable`: the table kept, else the state's if complete.
fn cached(meta: &Meta) -> Option<Table> {
    let kept = (meta.store).with(meta.device.ieee_addr, STORE, |t: &mut Option<Table>| *t);
    if kept.is_some() {
        return kept;
    }
    let table = PROPERTIES.map(|property| {
        let value = meta.state.get(property).and_then(Json::as_f64)?;
        Some(js::math_round(value * 100.0))
    });
    table.iter().all(Option::is_some).then_some(table)
}

/// `decodeW600PresetTemperatureTable`: `[id, _, _, hundredths]` of each entry
fn decode(data: &[u8]) -> Option<Table> {
    let (count, entries) = data.split_first()?;
    let mut table = Table::default();
    let (entries, _) = entries.as_chunks::<5>();
    for &[preset, _, _, low, high] in entries.iter().take((*count).into()) {
        if let Some(i) = PRESETS.iter().position(|(_, id)| *id == preset) {
            table[i] = Some(u16::from_le_bytes([low, high]).into());
        }
    }
    table.iter().any(Option::is_some).then_some(table)
}

/// `encodeW600PresetTemperatureTable`
fn encode(table: &Table) -> Result<Vec<u8>> {
    let mut data = vec![5];
    for ((name, id), value) in PRESETS.iter().zip(table) {
        let Some(value) = value else {
            bail!("Missing cached value for {name} preset temperature");
        };
        data.extend([*id, 0, 0]);
        let format = js::buffer::IntFormat::unsigned(2, js::buffer::Endian::Little);
        data.extend(js::buffer::number_bytes(*value, format)?);
    }
    Ok(data)
}

/// `parseW600HalfDegreeTemperature(value, key, 5, 30)`
fn parse(value: &Json, key: &str) -> Result<f64> {
    let number = finite_number(value, key)?;
    if !(5.0..=30.0).contains(&number) {
        bail!("{key} must be between 5 and 30");
    }
    let scaled = js::math_round(number * 100.0);
    if scaled % 50.0 != 0.0 {
        bail!("{key} must use 0.5 C steps");
    }
    Ok(scaled)
}

fn set(key: &str, value: &Json, set: &SetMeta) -> Result<SetResult> {
    set.assert_endpoint()?;
    let mut table = cached(&set.meta).ok_or_else(|| {
        anyhow!(
            "Preset temperature table is unknown. Read the preset temperature properties first."
        )
    })?;
    let preset = (PROPERTIES.iter().position(|p| *p == key))
        .ok_or_else(|| anyhow!("unknown preset temperature '{key}'"))?;
    let temperature = parse(value, key)?;
    table[preset] = Some(temperature);
    let data = json!(encode(&table)?);
    let keep = Action::for_device(move |device, store, _| {
        store.with(device.ieee_addr, STORE, |t: &mut Option<Table>| {
            *t = Some(table);
        });
        vec![]
    });
    Ok(SetResult {
        actions: vec![
            lumi_write(attr::PRESET_TEMPERATURE_TABLE, dt::OCTET_STR, data),
            keep,
        ],
        state: Payload::from_iter([(key.to_string(), number_json(temperature / 100.0))]),
    })
}

fn convert(msg: &ZclMessage, meta: &Meta) -> Option<Payload> {
    let table = decode(&bytes(msg, attr::PRESET_TEMPERATURE_TABLE)?)?;
    (meta.store).with(meta.device.ieee_addr, STORE, |t: &mut Option<Table>| {
        *t = Some(table);
    });
    let mut p = Payload::new();
    for (property, value) in PROPERTIES.iter().zip(table) {
        if let Some(value) = value {
            p.set(property, number_json(value / 100.0));
        }
    }
    Some(p)
}

pub fn preset_temperature_table() -> Extend {
    let expose = |property: &str, label: &str, description: &str| {
        Expose::numeric(property, access::ALL)
            .with_label(label)
            .with_value_min(json!(5))
            .with_value_max(json!(30))
            .with_value_step(json!(0.5))
            .with_unit("°C")
            .with_description(description)
            .with_category("config")
    };
    let [home, away, sleep, vacation, wind_down] = PROPERTIES;
    Extend {
        exposes: vec![
            expose(home, "Home temperature", "Home preset temperature"),
            expose(away, "Away temperature", "Away preset temperature"),
            expose(sleep, "Sleep temperature", "Sleep preset temperature"),
            expose(
                vacation,
                "Vacation temperature",
                "Vacation preset temperature",
            ),
            expose(
                wind_down,
                "Wind down temperature",
                "Wind-down preset temperature",
            ),
        ],
        from_zigbee: vec![fz(LUMI, REPORT, vec![], Arc::new(convert))],
        to_zigbee: vec![
            ToZigbee::new(PROPERTIES)
                .on_set(set)
                .get_actions(vec![lumi_read(attr::PRESET_TEMPERATURE_TABLE)]),
        ],
        configure: vec![safe_read(&[attr::PRESET_TEMPERATURE_TABLE])],
        ..Default::default()
    }
}
