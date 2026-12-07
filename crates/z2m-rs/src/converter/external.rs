//! Transactional external converter file management.
//!
//! Upstream `ExternalJSExtension` writes a file, imports it in a fresh module
//! instance, loads/removes definitions and re-resolves devices. The Rust port
//! validates a temporary copy first and only commits the file after the worker
//! accepts it. The previous module set remains active on any failure.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;

use crate::converter::ConverterDispatcher;
use crate::zigbee::Zigbee;

const MAX_EXTERNAL_CODE_BYTES: usize = 1024 * 1024;
const TMP_PREFIX: &str = ".tmp-ed42d4f2-";

/// Serializes save/remove transactions. The converter worker itself is
/// single-threaded, but file replacement and registry rebuild must not
/// interleave between two MQTT requests.
static EXTERNAL_UPDATE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Clone, Debug)]
pub struct ExternalModule {
    pub name: String,
    pub path: PathBuf,
}

pub fn external_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("external_converters")
}

/// Active module files in deterministic filename order. `.mjs` is included so
/// startup/save validation can return the explicit unsupported-ESM error and
/// quarantine it; `.invalid`, tmp files and non-JS files are skipped.
pub fn list_modules(data_dir: &Path) -> Result<Vec<ExternalModule>, String> {
    let directory = external_dir(data_dir);
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(format!(
                "cannot read external converters at {}: {error}",
                directory.display()
            ))
        }
    };
    let mut modules = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("external converter entry: {error}"))?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with(TMP_PREFIX) || name.ends_with(".invalid") || !path.is_file() {
            continue;
        }
        if name.ends_with(".js") || name.ends_with(".cjs") {
            modules.push(ExternalModule { name, path });
        }
    }
    modules.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(modules)
}

pub fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.chars().any(char::is_control)
    {
        return Err("Invalid external converter name".to_owned());
    }
    if name.ends_with(".mjs") {
        return Err(
            "unsupported ESM: '.mjs' modules are not supported; use CommonJS .js/.cjs".to_owned(),
        );
    }
    if !(name.ends_with(".js") || name.ends_with(".cjs")) {
        return Err("JavaScript file must have '.js' or '.cjs' extension".to_owned());
    }
    Ok(())
}

fn checked_target(data_dir: &Path, name: &str) -> Result<PathBuf, String> {
    validate_name(name)?;
    let directory = external_dir(data_dir);
    let target = directory.join(name);
    if target
        .symlink_metadata()
        .is_ok_and(|metadata| metadata.file_type().is_symlink())
    {
        return Err(format!(
            "External converter '{}' is a symlink and is not allowed",
            target.display()
        ));
    }
    let canonical_dir = directory
        .canonicalize()
        .map_err(|error| format!("external converter directory: {error}"))?;
    let parent = target
        .parent()
        .and_then(|parent| parent.canonicalize().ok())
        .ok_or_else(|| "external converter directory does not exist".to_owned())?;
    if parent != canonical_dir {
        return Err("External converter path is outside the allowed directory".to_owned());
    }
    Ok(target)
}

async fn apply(zigbee: &Arc<Zigbee>, modules: &[ExternalModule]) -> Result<(), String> {
    let dispatcher = zigbee
        .converter_dispatcher()
        .ok_or_else(|| "External converter runtime is not active".to_owned())?;
    let pairs: Vec<(String, PathBuf)> = modules
        .iter()
        .map(|module| (module.name.clone(), module.path.clone()))
        .collect();
    dispatcher.clear_external_prepared_cache();
    dispatcher.reload_external_modules(&pairs).await?;
    dispatcher.rebuild_registry(zigbee).await?;
    Ok(())
}

fn module_names(value: &Value) -> Option<Vec<String>> {
    let result = value.get("result").unwrap_or(value);
    result
        .get("modules")
        .and_then(Value::as_array)
        .map(|modules| {
            modules
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
}

/// Restore the previous JS module set and Rust registry. Returns an explicit
/// error when either the worker or registry did not reach the expected state.
async fn rollback(zigbee: &Arc<Zigbee>, modules: &[ExternalModule]) -> Result<(), String> {
    let dispatcher = zigbee
        .converter_dispatcher()
        .ok_or_else(|| "External converter runtime is not active".to_owned())?;
    let pairs: Vec<(String, PathBuf)> = modules
        .iter()
        .map(|module| (module.name.clone(), module.path.clone()))
        .collect();
    dispatcher.clear_external_prepared_cache();
    let value = dispatcher
        .reload_external_modules(&pairs)
        .await
        .map_err(|error| format!("rollback reload failed: {error}"))?;
    let expected: Vec<String> = modules.iter().map(|module| module.name.clone()).collect();
    match module_names(&value) {
        Some(actual) if actual == expected => {}
        Some(actual) => {
            return Err(format!(
                "rollback worker module set mismatch: expected {expected:?}, got {actual:?}"
            ))
        }
        None => return Err("rollback worker did not report its module set".to_owned()),
    }
    dispatcher
        .rebuild_registry(zigbee)
        .await
        .map_err(|error| format!("rollback registry rebuild failed: {error}"))?;
    Ok(())
}

fn names(modules: &[ExternalModule]) -> Vec<String> {
    modules.iter().map(|module| module.name.clone()).collect()
}

pub async fn save(
    zigbee: &Arc<Zigbee>,
    data_dir: &Path,
    name: &str,
    code: &str,
) -> Result<(), String> {
    let _update = EXTERNAL_UPDATE_LOCK.lock().await;
    if code.is_empty() {
        return Err("Invalid payload".to_owned());
    }
    if code.len() > MAX_EXTERNAL_CODE_BYTES {
        return Err("External converter code is too large".to_owned());
    }
    validate_name(name)?;
    let directory = external_dir(data_dir);
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("cannot create external converter directory: {error}"))?;
    let target = checked_target(data_dir, name)?;
    let dispatcher = zigbee
        .converter_dispatcher()
        .ok_or_else(|| "External converter runtime is not active".to_owned())?;
    let temporary = directory.join(format!(
        "{TMP_PREFIX}{}-{}.tmp",
        std::process::id(),
        zigbee_apiarist::utils::datetime::now_ms()
    ));
    std::fs::write(&temporary, code)
        .map_err(|error| format!("cannot write external converter: {error}"))?;
    if let Err(error) = dispatcher.validate_external_module(name, &temporary).await {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!("{name} contains invalid code: {error}"));
    }
    let previous = std::fs::read(&target).ok();
    let previous_modules = list_modules(data_dir)?;
    std::fs::rename(&temporary, &target)
        .map_err(|error| format!("cannot commit external converter: {error}"))?;
    let modules = list_modules(data_dir)?;
    match apply(zigbee, &modules).await {
        Ok(()) => Ok(()),
        Err(error) => {
            if let Some(previous) = previous {
                let _ = std::fs::write(&target, previous);
            } else {
                let _ = std::fs::remove_file(&target);
            }
            let restored = list_modules(data_dir)
                .map_err(|restore| format!("{error}; rollback file scan failed: {restore}"))?;
            if names(&restored) != names(&previous_modules) {
                return Err(format!(
                    "{error}; rollback file set mismatch: expected {:?}, got {:?}",
                    names(&previous_modules),
                    names(&restored)
                ));
            }
            rollback(zigbee, &previous_modules)
                .await
                .map_err(|rollback| format!("{error}; {rollback}"))?;
            Err(error)
        }
    }
}

pub async fn remove(zigbee: &Arc<Zigbee>, data_dir: &Path, name: &str) -> Result<(), String> {
    let _update = EXTERNAL_UPDATE_LOCK.lock().await;
    validate_name(name)?;
    let target = checked_target(data_dir, name)?;
    if !target.is_file() {
        return Err(format!("{name} ({}) doesn't exist", target.display()));
    }
    let previous_modules = list_modules(data_dir)?;
    let backup = external_dir(data_dir).join(format!(
        "{TMP_PREFIX}remove-{}-{}",
        std::process::id(),
        zigbee_apiarist::utils::datetime::now_ms()
    ));
    std::fs::rename(&target, &backup)
        .map_err(|error| format!("cannot remove external converter: {error}"))?;
    let modules = list_modules(data_dir)?;
    match apply(zigbee, &modules).await {
        Ok(()) => {
            let _ = std::fs::remove_file(&backup);
            Ok(())
        }
        Err(error) => {
            let _ = std::fs::rename(&backup, &target);
            let restored = list_modules(data_dir)
                .map_err(|restore| format!("{error}; rollback file scan failed: {restore}"))?;
            if names(&restored) != names(&previous_modules) {
                return Err(format!(
                    "{error}; rollback file set mismatch: expected {:?}, got {:?}",
                    names(&previous_modules),
                    names(&restored)
                ));
            }
            rollback(zigbee, &previous_modules)
                .await
                .map_err(|rollback| format!("{error}; {rollback}"))?;
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unsafe_names_and_esm() {
        assert!(validate_name("converter.js").is_ok());
        assert!(validate_name("converter.cjs").is_ok());
        assert!(validate_name("../escape.js").is_err());
        assert!(validate_name("a/b.js").is_err());
        assert!(validate_name("converter.mjs")
            .unwrap_err()
            .contains("unsupported ESM"));
        assert!(validate_name("converter.txt").is_err());
    }
}
