//! Opt-in lazy converter startup for the real bridge lifecycle.
//!
//! The default bridge path is unchanged. When `Z2M_CONVERTER_LAZY=1` is set,
//! `install_from_env` resolves the paired devices from `database.db`, loads only
//! their converter closures, materializes an immutable runtime generation and
//! installs the dispatcher on `Zigbee` before the coordinator starts. New
//! devices are prepared later by `Zigbee::schedule_converter_pairing`.
//!
//! `Z2M_CONVERTER_TRANSPORT` selects `endpoint` (real ZCL/ZDO operations through
//! the existing Endpoint model) or `dry-run` (records frames, never sends).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use converter_artifact::{CacheConfig, FetchError, LazyConfig, ModuleFetcher, ModuleRecord};
use serde_json::Value;

use crate::converter::http::HttpsFetcher;
use crate::converter::transport::{
    CustomClusterHandler, DeviceSaveHandler, DryRunEndpointTransport, EndpointTransport,
    InterviewHandler,
};
use crate::converter::{ConverterDispatcher, ConverterTransport, DispatcherConfig};
use crate::zigbee::Zigbee;
use zigbee_apiarist::zspec::zcl::utils::Cluster;

/// Fetcher for an artifact installed on disk (no network).
pub struct ArtifactDirFetcher {
    directory: PathBuf,
}

impl ArtifactDirFetcher {
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }
}

impl ModuleFetcher for ArtifactDirFetcher {
    fn fetch(&self, module: &ModuleRecord) -> Result<Vec<u8>, FetchError> {
        std::fs::read(self.directory.join(&module.file)).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                FetchError::NotFound
            } else {
                FetchError::Network(error.to_string())
            }
        })
    }
}

#[derive(Debug, Clone)]
pub struct LazyStartupConfig {
    pub artifact_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub herdsman_dir: PathBuf,
    pub database: PathBuf,
    pub allow_network: bool,
    /// `endpoint` (real) or `dry-run` (recording).
    pub transport: String,
    /// `file` (installed artifact) or `https` (trusted manifest retrieval).
    pub fetch: String,
    /// External converter modules, when `advanced.enable_external_js` is
    /// enabled. Upstream `externalConverters` loads every `.js`/`.cjs` file
    /// from `<data>/external_converters`; `.mjs` is rejected as unsupported
    /// ESM. Deterministic filename order is used for reload/registration.
    pub external_paths: Vec<PathBuf>,
}

impl LazyStartupConfig {
    /// Read the opt-in configuration. `Ok(None)` means lazy mode is disabled.
    pub fn from_env(data_path: &Path) -> Result<Option<Self>, String> {
        if std::env::var("Z2M_CONVERTER_LAZY").ok().as_deref() != Some("1") {
            return Ok(None);
        }
        let transport =
            std::env::var("Z2M_CONVERTER_TRANSPORT").unwrap_or_else(|_| "dry-run".to_owned());
        if transport != "dry-run" && transport != "endpoint" {
            return Err(format!(
                "unsupported converter transport '{transport}'; use 'endpoint' or 'dry-run'"
            ));
        }
        let artifact_dir = required_path("Z2M_CONVERTER_ARTIFACT_DIR")?;
        let herdsman_dir = required_path("Z2M_CONVERTER_HERDSMAN_DIR")?;
        let cache_dir = std::env::var("Z2M_CONVERTER_CACHE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| data_path.join("converter-cache"));
        let runtime_dir = std::env::var("Z2M_CONVERTER_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| data_path.join("converter-runtime"));
        let fetch = std::env::var("Z2M_CONVERTER_FETCH").unwrap_or_else(|_| "file".to_owned());
        if fetch != "file" && fetch != "https" {
            return Err(format!(
                "unsupported converter fetch '{fetch}'; use 'file' or 'https'"
            ));
        }
        let allow_network =
            std::env::var("Z2M_CONVERTER_ALLOW_NETWORK").ok().as_deref() == Some("1");
        Ok(Some(Self {
            artifact_dir,
            cache_dir,
            runtime_dir,
            herdsman_dir,
            database: data_path.join("database.db"),
            allow_network,
            transport,
            fetch,
            external_paths: Vec::new(),
        }))
    }
}

/// Resolve the external converter module for the lazy runtime.
///
/// Upstream `externalConverters` starts only when
/// `advanced.enable_external_js` is true and loads every `.js`/`.cjs`/`.mjs`
/// file from `<data>/external_converters` (`externalJS.ts:104-112,203-210`).
/// This port loads every `.js`/`.cjs` module in deterministic filename order;
/// `.mjs` is passed to startup validation so it can be rejected/quarantined as
/// unsupported ESM.
fn external_converter(data_path: &Path, settings: &Value) -> Result<Vec<PathBuf>, String> {
    let enabled = settings
        .get("advanced")
        .and_then(|advanced| advanced.get("enable_external_js"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !enabled {
        return Ok(Vec::new());
    }
    let directory = data_path.join("external_converters");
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
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("external converter entry: {error}"))?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with(".tmp-ed42d4f2-") || name.ends_with(".invalid") {
            continue;
        }
        if name.ends_with(".js") || name.ends_with(".cjs") || name.ends_with(".mjs") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn required_path(name: &str) -> Result<PathBuf, String> {
    std::env::var(name)
        .map(PathBuf::from)
        .map_err(|_| format!("{name} is required when Z2M_CONVERTER_LAZY=1"))
}

/// Install the lazy dispatcher on the bridge. Returns whether lazy mode was
/// enabled; an explicit error disables it instead of silently falling back.
pub async fn install_from_env(
    zigbee: &Arc<Zigbee>,
    data_path: &Path,
    settings: &Value,
) -> Result<bool, String> {
    let Some(mut config) = LazyStartupConfig::from_env(data_path)? else {
        return Ok(false);
    };
    config.external_paths = external_converter(data_path, settings)?;
    let resolver = {
        let zigbee = Arc::downgrade(zigbee);
        Arc::new(move |ieee: &str, endpoint: u8| {
            let zigbee = zigbee.upgrade()?;
            let device = zigbee.resolve_device(ieee)?;
            device.zh.get_endpoint(endpoint)
        })
    };
    let custom_cluster: CustomClusterHandler = {
        let zigbee = Arc::downgrade(zigbee);
        Arc::new(move |ieee: &str, name: &str, definition: &Value| {
            let zigbee = zigbee
                .upgrade()
                .ok_or_else(|| "bridge stopped".to_owned())?;
            let device = zigbee
                .resolve_device(ieee)
                .ok_or_else(|| format!("Device '{ieee}' does not exist"))?;
            let cluster = Cluster::from_json(definition)
                .ok_or_else(|| format!("invalid custom cluster '{name}'"))?;
            device.zh.add_custom_cluster(name, cluster)
        })
    };
    let interview: InterviewHandler = {
        let zigbee = Arc::downgrade(zigbee);
        Arc::new(move |ieee: String, ignore_cache: bool| {
            let zigbee = zigbee.clone();
            Box::pin(async move {
                let zigbee = zigbee
                    .upgrade()
                    .ok_or_else(|| "bridge stopped during interview".to_owned())?;
                zigbee.request_interview(&ieee, ignore_cache).await?;
                Ok(serde_json::json!({}))
            })
        })
    };
    let save: DeviceSaveHandler = {
        let zigbee = Arc::downgrade(zigbee);
        Arc::new(move |ieee: &str, operation: &Value| {
            let zigbee = zigbee
                .upgrade()
                .ok_or_else(|| "bridge stopped during device.save".to_owned())?;
            let device = zigbee
                .resolve_device(ieee)
                .ok_or_else(|| format!("Device '{ieee}' does not exist"))?;
            device.apply_saved_state(operation)
        })
    };
    let transport: Arc<dyn ConverterTransport> = match config.transport.as_str() {
        "endpoint" => Arc::new(
            EndpointTransport::with_handlers(
                resolver,
                Some(custom_cluster.clone()),
                Some(interview.clone()),
            )
            .with_device_save(save.clone()),
        ),
        "dry-run" => Arc::new(
            DryRunEndpointTransport::with_handlers(resolver, Some(custom_cluster), Some(interview))
                .with_device_save(save),
        ),
        other => return Err(format!("unsupported converter transport '{other}'")),
    };
    let fetcher: Arc<dyn ModuleFetcher> = match config.fetch.as_str() {
        "file" => Arc::new(ArtifactDirFetcher::new(&config.artifact_dir)),
        "https" => {
            if !config.allow_network {
                return Err(
                    "Z2M_CONVERTER_FETCH=https requires Z2M_CONVERTER_ALLOW_NETWORK=1".to_owned(),
                );
            }
            Arc::new(
                HttpsFetcher::from_artifact_dir(&config.artifact_dir)
                    .map_err(|error| format!("converter artifact fetch: {error}"))?,
            )
        }
        other => return Err(format!("unsupported converter fetch '{other}'")),
    };
    let dispatcher = install(zigbee, &config, transport, fetcher).await?;
    zigbee.set_converter_dispatcher(Arc::clone(&dispatcher));
    Ok(true)
}

/// Install the lazy dispatcher with an explicit transport. Shared by the env
/// entry point and tests.
pub async fn install(
    zigbee: &Arc<Zigbee>,
    config: &LazyStartupConfig,
    transport: Arc<dyn ConverterTransport>,
    fetcher: Arc<dyn ModuleFetcher>,
) -> Result<Arc<ConverterDispatcher>, String> {
    let mut dispatcher_config = DispatcherConfig::new(&config.artifact_dir, &config.herdsman_dir);
    let external_root = config
        .database
        .parent()
        .map(|parent| parent.join("external_converters"))
        .unwrap_or_default();
    let _ = std::fs::create_dir_all(&external_root);
    dispatcher_config.runtime.external_roots = vec![external_root];
    dispatcher_config.runtime.external_paths = config.external_paths.clone();
    dispatcher_config.runtime.external_path =
        config.external_paths.first().cloned().unwrap_or_default();
    // A waiting interview must not stop reports for other devices. The worker
    // is still a single interpreter; this only lets independent devices have
    // a job in flight while another job waits on its host promise.
    dispatcher_config.runtime.max_concurrent_jobs = std::env::var("Z2M_CONVERTER_MAX_CONCURRENT")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(4);
    // The host deadline must outlive the lane deadline; otherwise the runtime
    // rejects a long interview before the lane can return its explicit error.
    if let Some(seconds) = std::env::var("Z2M_INTERVIEW_TIMEOUT_SECS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
    {
        dispatcher_config.runtime.interview_host_timeout =
            Duration::from_secs(seconds.saturating_add(5));
    }
    let dispatcher = ConverterDispatcher::start_lazy(
        dispatcher_config,
        transport,
        LazyConfig {
            artifact_dir: config.artifact_dir.clone(),
            cache: CacheConfig::new(&config.cache_dir),
            host_abi: 1,
            engine: "quickjs-oxide".to_owned(),
            engine_version: "0.5.0".to_owned(),
        },
        config.database.clone(),
        fetcher,
        config.runtime_dir.clone(),
        config.allow_network,
    )
    .await?;
    let external_paths = if config.external_paths.is_empty() {
        Vec::new()
    } else {
        config.external_paths.clone()
    };
    if !external_paths.is_empty() {
        let mut active = Vec::new();
        for path in external_paths {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default();
            match dispatcher.validate_external_module(&name, &path).await {
                Ok(_) => active.push((name, path)),
                Err(error) => {
                    let invalid = path.with_file_name(format!("{name}.invalid"));
                    let _ = std::fs::rename(&path, &invalid);
                    zigbee.logger().lock().unwrap().error(
                        &format!(
                            "Invalid external converter '{}' was ignored and renamed to '{}' ({error})",
                            path.display(),
                            invalid.display()
                        ),
                        "z2m",
                    );
                }
            }
        }
        dispatcher
            .reload_external_modules(&active)
            .await
            .map_err(|error| format!("external converter reload: {error}"))?;
    }
    let report = dispatcher.startup_report().unwrap_or_default();
    zigbee.logger().lock().unwrap().info(
        &format!(
            "Lazy converters ({}): {} of {} paired devices resolved, {} module(s), {} byte(s) fetched, runtime generation '{}'",
            config.transport,
            report.resolved,
            report.devices,
            report.modules_loaded.len(),
            report.network_bytes,
            dispatcher
                .runtime_root()
                .and_then(|root| root.file_name().map(|name| name.to_string_lossy().to_string()))
                .unwrap_or_default(),
        ),
        "z2m",
    );
    for (ieee, error) in &report.failed {
        zigbee
            .logger()
            .lock()
            .unwrap()
            .debug(&format!("Lazy converters: {ieee}: {error}"), "z2m");
    }
    Ok(dispatcher)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn temp_data() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "z2m-startup-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn enabled() -> Value {
        json!({"advanced": {"enable_external_js": true}})
    }

    #[test]
    fn external_converter_is_skipped_when_external_js_is_disabled() {
        let data = temp_data();
        let dir = data.join("external_converters");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("one.js"), "module.exports = {};").unwrap();
        let settings = json!({"advanced": {"enable_external_js": false}});
        assert!(external_converter(&data, &settings).unwrap().is_empty());
    }

    #[test]
    fn external_converter_lists_multiple_modules_in_filename_order() {
        let data = temp_data();
        let dir = data.join("external_converters");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("two.js"), "module.exports = {};").unwrap();
        std::fs::write(dir.join("one.cjs"), "module.exports = {};").unwrap();
        std::fs::write(dir.join("ignore.txt"), "not a module").unwrap();
        std::fs::write(dir.join("bad.js.invalid"), "invalid").unwrap();
        let found = external_converter(&data, &enabled()).unwrap();
        assert_eq!(found, vec![dir.join("one.cjs"), dir.join("two.js")]);
    }

    #[test]
    fn external_converter_includes_mjs_for_startup_quarantine() {
        let data = temp_data();
        let dir = data.join("external_converters");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("esm.mjs"), "export default {};").unwrap();
        let found = external_converter(&data, &enabled()).unwrap();
        assert_eq!(found, vec![dir.join("esm.mjs")]);
    }

    #[test]
    fn external_converter_ignores_a_missing_directory() {
        let data = temp_data();
        assert!(external_converter(&data, &enabled()).unwrap().is_empty());
    }
}

/// The JSON log payload used by diagnostics/tests.
#[doc(hidden)]
pub fn startup_summary(dispatcher: &ConverterDispatcher) -> Value {
    let report = dispatcher.startup_report().unwrap_or_default();
    serde_json::json!({
        "devices": report.devices,
        "resolved": report.resolved,
        "modules": report.modules_loaded,
        "networkBytes": report.network_bytes,
        "cacheBytes": report.cache_bytes,
        "failed": report.failed,
        "runtimeRoot": dispatcher.runtime_root(),
    })
}
