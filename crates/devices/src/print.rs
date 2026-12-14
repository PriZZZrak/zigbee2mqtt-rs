//! The `bridge/devices` definition payload of a device (`print-definition`), to compare a script
//! with herdsman-converters (the migrate-converter skill's `rhaiport compare`).

use std::path::PathBuf;

use anyhow::Result;
use serde_json::json;

use crate::{Location, Registry, Source};
use model::database::DeviceRecord;
use protocol::types::DeviceType;

/// What the device looks like besides its model ID.
#[derive(Debug, Default)]
pub struct PrintOptions {
    /// `manufacturerName`, for fingerprints
    pub manufacturer: Option<String>,
    /// `applicationVersion`, for fingerprints
    pub app_version: Option<u64>,
    /// `softwareBuildID`, for fingerprints
    pub sw_build_id: Option<String>,
    /// The definition to use when no device matches (fingerprints with endpoints)
    pub model: Option<String>,
    /// Scripts below this directory instead of the definitions built into the binary
    pub devices: Option<PathBuf>,
    /// Exposes for herdsman's dummy device (`{isDummyDevice: true}`, as in `bridge/definitions`)
    pub dummy: bool,
}

/// The definitions `print-definition` matches against: the scripts below `devices`, or the bundled ones.
/// Their index is cached in the temporary directory (one file per definitions directory), so
/// only the scripts changed since the last run are evaluated again.
pub fn load_registry(devices: Option<&std::path::Path>) -> Result<Registry> {
    let location = devices.map_or(Location::Bundled, Location::Dir);
    let cache = std::env::temp_dir().join(index_cache_name(devices));
    Registry::load_dirs(&[(location, Source::Native)], Some(&cache))
}

/// The index cache's file name for `devices` (the bundled definitions without one).
fn index_cache_name(devices: Option<&std::path::Path>) -> String {
    use std::hash::{Hash, Hasher};
    let Some(dir) = devices else {
        return "zigbee2mqtt-rs-print-definition-bundled.json".into();
    };
    let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    // `DefaultHasher::new()` has fixed keys: the same name in every run
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    dir.hash(&mut hasher);
    format!(
        "zigbee2mqtt-rs-print-definition-{:016x}.json",
        hasher.finish()
    )
}

/// Prints `{"model_id": .., "definition": <payload with zigbee_model>}` per model ID, one per line;
/// an unmatched model ID prints `{"model_id": .., "error": ..}`. Returns whether all matched.
pub fn print_definitions(
    model_ids: &[String],
    options: &PrintOptions,
    out: &mut impl std::io::Write,
) -> Result<bool> {
    let registry = load_registry(options.devices.as_deref())?;
    print_with(&registry, model_ids, options, out)
}

/// [`print_definitions`] with a registry already loaded (`print-definition --batch`, one request
/// per line); `options.devices` is ignored.
pub fn print_with(
    registry: &Registry,
    model_ids: &[String],
    options: &PrintOptions,
    out: &mut impl std::io::Write,
) -> Result<bool> {
    let mut all = true;
    for model_id in model_ids {
        let dev = DeviceRecord {
            id: 2,
            device_type: DeviceType::Router,
            ieee_addr: protocol::types::Ieee(0x0015_8d00_0123_4567),
            nwk_addr: 0x1234,
            model_id: Some(model_id.clone()),
            manuf_name: options.manufacturer.clone(),
            app_version: options.app_version,
            sw_build_id: options.sw_build_id.clone(),
            ..Default::default()
        };
        // a definition matching only by fingerprint endpoints is found by its model
        let by_model = || {
            let model = options.model.as_deref()?;
            let i = registry.index().iter().position(|e| &*e.model == model)?;
            registry.definition(i)
        };
        let line = match registry.find_device(&dev).or_else(by_model) {
            Some(def) => {
                let mut payload = def.payload((!options.dummy).then_some(&dev));
                payload["zigbee_model"] = json!(def.zigbee_model);
                json!({"model_id": model_id, "definition": payload})
            }
            None => {
                all = false;
                json!({"model_id": model_id, "error": "no definition matches the device"})
            }
        };
        writeln!(out, "{line}")?;
    }
    Ok(all)
}

/// `print-definition --site <file>`: the supported devices of the documentation site
/// (`devices.json`), from the bundled definitions and `docs/verified.yaml` below `docs_dir`.
pub fn write_site_devices(docs_dir: &std::path::Path, out: &std::path::Path) -> Result<usize> {
    let registry = Registry::load_dirs(&[(Location::Bundled, Source::Native)], None)?;
    let curated = super::docs::read_curated(docs_dir)?;
    let devices = super::docs::site_devices(&registry, &curated)?;
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(out, serde_json::to_vec(&devices)?)?;
    Ok(devices.len())
}
