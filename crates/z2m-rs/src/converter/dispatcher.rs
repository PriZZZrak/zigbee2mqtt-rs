// Production converter dispatcher for the Rust bridge.
//
// The dispatcher owns one `converter_runtime::ConverterRuntime` worker and
// exposes asynchronous operations to the existing extensions. Job completion
// is delivered through the runtime event channel; no bridge code calls the
// runtime's blocking `wait()`.
//
// Definitions prepared by the runtime are exposed as ordinary
// `zigbee_converters::Definition` values, so Receive/Publish/Configure/OnEvent
// keep their existing upstream flow. Built-in and external JS definitions use
// the same adapter and the same worker.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use converter_runtime::{
    CancelDeviceStatus, ConverterRuntime, HostRequest, HostResult, JobEvent, JobId, JobOutcome,
    JobRequest, JobState, RuntimeConfig, RuntimeSnapshot, ShutdownStatus, SubmitError,
};
use serde_json::{json, Map, Value};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use zigbee_apiarist::controller::model::device::Device as ZhDevice;
use zigbee_apiarist::controller::model::endpoint::Endpoint as ZhEndpoint;
use zigbee_converters::{
    ConvertData, ConvertMeta, Definition, DefinitionRef, Expose, Exposes, FromZigbeeConverter,
    OnEventEvent, PublishCallback, ToMeta, ToTarget, ToZigbeeConverter, ToZigbeeResult,
};

use converter_artifact::{
    DeviceEndpoint, DeviceProfile, DeviceType, LazyConfig, LazyLoader, ModuleFetcher, StartupReport,
};

use crate::converter::transport::{ConverterTransport, OfflineMockTransport};
use crate::zigbee::Zigbee;

type PendingResult = Result<JobOutcome, String>;

#[derive(Clone, Debug)]
pub struct DispatcherConfig {
    pub runtime: RuntimeConfig,
    /// Try the configured external converter file before the package database.
    pub prefer_external: bool,
}

impl DispatcherConfig {
    pub fn new(
        package_root: impl Into<std::path::PathBuf>,
        herdsman_root: impl Into<std::path::PathBuf>,
    ) -> Self {
        Self {
            runtime: RuntimeConfig::new(package_root, herdsman_root),
            prefer_external: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DefinitionMetadata {
    pub model: String,
    pub vendor: String,
    pub description: String,
    pub zigbee_model: Vec<String>,
    pub endpoint: Vec<(String, u8)>,
    pub version: String,
    from_zigbee: Vec<(String, Vec<String>)>,
    to_zigbee: Vec<Vec<String>>,
    has_configure: bool,
    has_on_event: bool,
    exposes: Vec<Expose>,
    pub static_exposes: bool,
    meta: Value,
}

/// Exact location of a prepared definition inside a package module. Upstream
/// `findDefinition` (`zigbee-herdsman-converters/dist/index.js`) receives the
/// module and index from `findByDevice`; the lazy path must carry both so a
/// later `fromZigbee`/`onEvent` job does not fall back to the first
/// `models-index.json` candidate for the device modelID.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DefinitionLocator {
    /// `devices/<file>.js` relative to the artifact root; `None` for external.
    pub file: Option<String>,
    /// Zero-based index in the module `definitions` array.
    pub index: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct PreparedDefinition {
    pub definition: DefinitionRef,
    pub metadata: DefinitionMetadata,
    pub source: String,
    pub locator: DefinitionLocator,
    /// Model key used to locate the definition in the runtime (the device
    /// modelID / zigbeeModel that matched the index).
    pub lookup_model: String,
}

pub struct ConverterDispatcher {
    runtime: Arc<Mutex<ConverterRuntime>>,
    pending: Arc<Mutex<HashMap<JobId, oneshot::Sender<PendingResult>>>>,
    transport: Arc<dyn ConverterTransport>,
    config: DispatcherConfig,
    generation: AtomicU64,
    event_task: Mutex<Option<JoinHandle<()>>>,
    host_task: Mutex<Option<JoinHandle<()>>>,
    lazy: Mutex<Option<Arc<LazyLoader>>>,
    lazy_fetcher: Mutex<Option<Arc<dyn ModuleFetcher>>>,
    runtime_root: Mutex<Option<std::path::PathBuf>>,
    startup_report: Mutex<Option<StartupReport>>,
    prepared_cache: Mutex<HashMap<String, PreparedDefinition>>,
}

impl ConverterDispatcher {
    /// Start the JS worker off the Tokio reactor and install the event/host
    /// forwarding channels.
    pub async fn start(
        config: DispatcherConfig,
        transport: Arc<dyn ConverterTransport>,
    ) -> Result<Arc<Self>, String> {
        let runtime_config = config.runtime.clone();
        let runtime = tokio::task::spawn_blocking(move || ConverterRuntime::new(runtime_config))
            .await
            .map_err(|error| format!("converter runtime task: {error}"))??;
        let dispatcher = Arc::new(Self {
            runtime: Arc::new(Mutex::new(runtime)),
            pending: Arc::new(Mutex::new(HashMap::new())),
            transport,
            config,
            generation: AtomicU64::new(1),
            event_task: Mutex::new(None),
            host_task: Mutex::new(None),
            lazy: Mutex::new(None),
            lazy_fetcher: Mutex::new(None),
            runtime_root: Mutex::new(None),
            startup_report: Mutex::new(None),
            prepared_cache: Mutex::new(HashMap::new()),
        });
        dispatcher.install_channels()?;
        Ok(dispatcher)
    }

    pub async fn with_offline_transport(config: DispatcherConfig) -> Result<Arc<Self>, String> {
        let transport: Arc<dyn ConverterTransport> = Arc::new(OfflineMockTransport::new());
        Self::start(config, transport).await
    }

    /// Start the dispatcher from a trusted artifact cache and the existing
    /// device database. Only modules needed by paired devices are materialized,
    /// into a new immutable runtime generation; the full device catalog is
    /// never copied and the previous generation is left intact for a worker
    /// that is still shutting down.
    pub async fn start_lazy(
        config: DispatcherConfig,
        transport: Arc<dyn ConverterTransport>,
        lazy_config: LazyConfig,
        database: std::path::PathBuf,
        fetcher: Arc<dyn ModuleFetcher>,
        runtime_base: std::path::PathBuf,
        allow_network: bool,
    ) -> Result<Arc<Self>, String> {
        let artifact_dir = lazy_config.artifact_dir.clone();
        let fetcher_for_task = Arc::clone(&fetcher);
        let prepared = tokio::task::spawn_blocking(move || {
            let lazy = LazyLoader::open(lazy_config)?;
            let report = lazy.startup(&database, fetcher_for_task.as_ref(), allow_network)?;
            let root = match lazy.reuse_runtime_package(&runtime_base, &report)? {
                Some(root) => root,
                None => lazy.materialize_runtime_package(&artifact_dir, &report, &runtime_base)?,
            };
            Ok::<_, converter_artifact::ArtifactError>((Arc::new(lazy), report, root))
        })
        .await
        .map_err(|error| format!("lazy loader task: {error}"))?
        .map_err(|error| error.to_string())?;
        let (lazy, report, root) = prepared;
        let mut config = config;
        config.runtime.package_root = root.clone();
        let dispatcher = Self::start(config, transport).await?;
        *dispatcher.startup_report.lock().unwrap() = Some(report);
        *dispatcher.lazy.lock().unwrap() = Some(lazy);
        *dispatcher.lazy_fetcher.lock().unwrap() = Some(fetcher);
        *dispatcher.runtime_root.lock().unwrap() = Some(root);
        Ok(dispatcher)
    }

    pub fn startup_report(&self) -> Option<StartupReport> {
        self.startup_report.lock().unwrap().clone()
    }

    /// Active immutable runtime package root used by the running worker.
    pub fn runtime_root(&self) -> Option<std::path::PathBuf> {
        self.runtime_root.lock().unwrap().clone()
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub fn transport(&self) -> Arc<dyn ConverterTransport> {
        self.transport.clone()
    }

    pub fn metrics(&self) -> converter_runtime::RuntimeMetrics {
        self.runtime.lock().unwrap().metrics()
    }

    /// Benchmark/diagnostics hook: force a full QuickJS GC in the worker.
    pub fn force_gc(&self) -> Result<(), String> {
        self.runtime.lock().unwrap().run_gc()
    }

    fn install_channels(self: &Arc<Self>) -> Result<(), String> {
        let (events, host_receiver) = {
            let runtime = self.runtime.lock().unwrap();
            (
                runtime
                    .take_events()
                    .ok_or_else(|| "converter runtime events already taken".to_owned())?,
                runtime
                    .take_host_receiver()
                    .ok_or_else(|| "converter runtime host receiver already taken".to_owned())?,
            )
        };

        // The runtime is std-channel based. A dedicated forwarding thread keeps
        // the blocking receive off the Tokio reactor.
        let (event_tx, mut event_rx) = tokio::sync::mpsc::unbounded_channel();
        std::thread::Builder::new()
            .name("converter-events".into())
            .spawn(move || {
                while let Ok(event) = events.recv() {
                    if event_tx.send(event).is_err() {
                        break;
                    }
                }
            })
            .map_err(|error| format!("spawn converter event forwarder: {error}"))?;

        let pending = Arc::clone(&self.pending);
        let event_task = tokio::spawn(async move {
            while let Some(event) = event_rx.recv().await {
                if let JobEvent::Finished(outcome) = event {
                    if let Some(sender) = pending.lock().unwrap().remove(&outcome.id) {
                        let _ = sender.send(Ok(outcome));
                    }
                }
            }
        });
        *self.event_task.lock().unwrap() = Some(event_task);

        // Host requests are forwarded on a bounded Tokio channel; the
        // forwarding thread blocks with backpressure instead of the reactor.
        let max_host_ops = self.config.runtime.max_pending_host_ops.max(1);
        let (host_tx, mut host_rx) = tokio::sync::mpsc::channel(max_host_ops);
        std::thread::Builder::new()
            .name("converter-host".into())
            .spawn(move || {
                while let Ok(request) = host_receiver.recv() {
                    if host_tx.blocking_send(request).is_err() {
                        break;
                    }
                }
            })
            .map_err(|error| format!("spawn converter host forwarder: {error}"))?;

        let runtime = Arc::clone(&self.runtime);
        let transport = Arc::clone(&self.transport);
        let host_task = tokio::spawn(async move {
            while let Some(request) = host_rx.recv().await {
                crate::util::hil_evidence::host_request(&request.device, &request.operation);
                if crate::converter::transport::is_interview_operation(&request.operation) {
                    // `device.interview` waits on the bridge interview lane.
                    // Keep the serial host loop free for reports/host reads.
                    let transport = Arc::clone(&transport);
                    let runtime = Arc::clone(&runtime);
                    tokio::spawn(async move {
                        let result = transport.execute(&request).await;
                        respond_host(&runtime, &request, result).await;
                    });
                    continue;
                }
                let result = transport.execute(&request).await;
                respond_host(&runtime, &request, result).await;
            }
        });
        *self.host_task.lock().unwrap() = Some(host_task);
        Ok(())
    }

    fn abort_tasks(&self) {
        if let Some(task) = self.event_task.lock().unwrap().take() {
            task.abort();
        }
        if let Some(task) = self.host_task.lock().unwrap().take() {
            task.abort();
        }
    }

    fn fail_pending(&self, reason: &str) {
        let mut pending = self.pending.lock().unwrap();
        for (_, sender) in pending.drain() {
            let _ = sender.send(Err(reason.to_owned()));
        }
    }

    async fn dispatch(&self, device: &str, scenario: Value) -> Result<JobOutcome, String> {
        let (sender, receiver) = oneshot::channel();
        let id = {
            let runtime = self.runtime.lock().unwrap();
            let id = runtime
                .submit(JobRequest {
                    device: device.to_owned(),
                    scenario,
                })
                .map_err(|error| match error {
                    SubmitError::Backpressure => "converter runtime backpressure".to_owned(),
                    SubmitError::Closed => "converter runtime closed".to_owned(),
                })?;
            self.pending.lock().unwrap().insert(id, sender);
            // A very fast job may finish before the pending entry or the event
            // task observes it; the retained outcome closes that race.
            if let Some(outcome) = runtime.outcome(id) {
                self.pending.lock().unwrap().remove(&id);
                return Ok(outcome);
            }
            id
        };

        let timeout = self.config.runtime.job_timeout
            + self
                .config
                .runtime
                .interview_host_timeout
                .max(self.config.runtime.host_timeout);
        match tokio::time::timeout(timeout, receiver).await {
            Ok(Ok(Ok(outcome))) => Ok(outcome),
            Ok(Ok(Err(reason))) => Err(reason),
            Ok(Err(_)) => Err("converter event channel closed".to_owned()),
            Err(_) => {
                self.pending.lock().unwrap().remove(&id);
                let _ = self.runtime.lock().unwrap().cancel(id);
                Err("converter dispatch timeout".to_owned())
            }
        }
    }

    fn completed_result(outcome: JobOutcome) -> Result<Value, String> {
        match outcome.state {
            JobState::Completed => Ok(outcome.result.unwrap_or(Value::Null)),
            JobState::Cancelled => Err(outcome
                .error
                .unwrap_or_else(|| "converter job cancelled".to_owned())),
            JobState::Failed => Err(outcome
                .error
                .unwrap_or_else(|| "converter job failed".to_owned())),
            state => Err(format!("converter job ended in state {state:?}")),
        }
    }

    fn definition_spec(source: &str, model: &str, locator: &DefinitionLocator) -> Value {
        let mut spec = json!({"source": source, "model": model});
        if let Some(file) = &locator.file {
            spec["file"] = json!(file);
        }
        if let Some(index) = locator.index {
            spec["index"] = json!(index);
        }
        spec
    }

    fn base_scenario(
        &self,
        source: &str,
        model: &str,
        locator: &DefinitionLocator,
    ) -> Map<String, Value> {
        let mut scenario = Map::new();
        scenario.insert(
            "definition".to_owned(),
            Self::definition_spec(source, model, locator),
        );
        scenario.insert("__useHostReadResult".to_owned(), json!(true));
        scenario
    }

    /// Validate an external module without activating it. Used before a
    /// transactional save/remove commit.
    pub async fn validate_external_module(
        &self,
        name: &str,
        path: &std::path::Path,
    ) -> Result<Value, String> {
        let scenario = json!({
            "kind": "externalValidate",
            "name": name,
            "path": path.to_string_lossy(),
        });
        let outcome = self.dispatch("external", scenario).await?;
        Self::completed_result(outcome)
    }

    /// Atomically replace the active external module set in the worker realm.
    /// The JS side builds and validates the new set before clearing the old
    /// modules, so a failed prepare keeps the previous working set.
    pub async fn reload_external_modules(
        &self,
        modules: &[(String, std::path::PathBuf)],
    ) -> Result<Value, String> {
        let modules: Vec<Value> = modules
            .iter()
            .map(|(name, path)| json!({"name": name, "path": path.to_string_lossy()}))
            .collect();
        let outcome = self
            .dispatch(
                "external",
                json!({"kind": "externalReload", "modules": modules}),
            )
            .await?;
        Self::completed_result(outcome)
    }

    /// Prepare only the external definition selected for this device.
    pub async fn prepare_external(
        self: &Arc<Self>,
        zh: &ZhDevice,
    ) -> Result<Option<PreparedDefinition>, String> {
        // No configured external module means no external source. Do not ask
        // the JS loader to read an empty path: the sandbox rejects it and a
        // no-external deployment (including the offline fixtures) must simply
        // fall through to the package definition.
        if self.config.runtime.external_paths.is_empty()
            && self.config.runtime.external_roots.is_empty()
            && self.config.runtime.external_path.as_os_str().is_empty()
        {
            return Ok(None);
        }
        match self
            .prepare_with_sources(zh, DefinitionLocator::default(), &["external"])
            .await
        {
            Ok(prepared) => Ok(Some(prepared)),
            Err(error) if error.contains("definition not found") => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Prepare the package definition selected by the lazy/resolver path.
    pub async fn prepare_package(
        self: &Arc<Self>,
        zh: &ZhDevice,
    ) -> Result<Option<PreparedDefinition>, String> {
        let locator = {
            let lazy = self.lazy.lock().unwrap();
            lazy.as_ref().map(|lazy| lazy.resolve(&device_profile(zh)))
        };
        let locator = match locator {
            Some(Some(resolution)) => DefinitionLocator {
                file: Some(runtime_definition_file(&resolution.file.path)),
                index: Some(resolution.file_index),
            },
            _ => DefinitionLocator::default(),
        };
        match self.prepare_with_sources(zh, locator, &["package"]).await {
            Ok(prepared) => Ok(Some(prepared)),
            Err(error) if error.contains("definition not found") => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn clear_external_prepared_cache(&self) {
        self.prepared_cache
            .lock()
            .unwrap()
            .retain(|key, _| !key.starts_with("external|"));
    }

    /// Rebuild the shared registry from freshly prepared external and package
    /// definitions. The old registry stays active until the complete new set
    /// is ready, then devices are told to re-resolve.
    pub async fn rebuild_registry(self: &Arc<Self>, zigbee: &Arc<Zigbee>) -> Result<usize, String> {
        let devices = zigbee.devices_iterator(|device| {
            device.r#type() != zigbee_apiarist::controller::database::DeviceType::Coordinator
        });
        let mut registry = zigbee_converters::DefinitionRegistry::new();
        let mut selected = Vec::new();
        for device in &devices {
            let external = self.prepare_external(&device.zh).await?;
            let package = match self.prepare_package(&device.zh).await {
                Ok(package) => package,
                Err(error) => {
                    zigbee.logger().lock().unwrap().debug(
                        &format!(
                            "Converter package definition unavailable for '{}': {error}",
                            device.ieee_addr()
                        ),
                        "z2m",
                    );
                    None
                }
            };
            if let Some(prepared) = &external {
                registry.register_shared_external(prepared.definition.clone());
            }
            if let Some(prepared) = &package {
                registry.register_shared(prepared.definition.clone());
            }
            if let Some(prepared) = external.as_ref().or(package.as_ref()) {
                selected.push((device.ieee_addr(), prepared.clone()));
            }
        }
        *zigbee.converters().lock().unwrap() = registry;
        for device in &devices {
            device.resolve_definition(true);
        }
        for (ieee, prepared) in selected {
            if let Some(device) = zigbee.resolve_device(&ieee) {
                self.record_definition_identity(&device.zh, &prepared);
            }
        }
        Ok(devices
            .iter()
            .filter(|device| device.definition().is_some())
            .count())
    }

    /// Prepare (evaluate and merge) a definition in the JS realm and expose it
    /// as an ordinary Definition for the existing extensions. When the lazy
    /// loader resolved the device, the exact module and index are carried into
    /// the runtime so bootstrap does not guess a different catalog entry.
    pub async fn prepare(self: &Arc<Self>, zh: &ZhDevice) -> Result<PreparedDefinition, String> {
        let resolution = {
            let lazy = self.lazy.lock().unwrap();
            lazy.as_ref().map(|lazy| lazy.resolve(&device_profile(zh)))
        };
        match resolution {
            Some(Some(resolution)) => {
                self.prepare_with_locator(
                    zh,
                    DefinitionLocator {
                        file: Some(runtime_definition_file(&resolution.file.path)),
                        index: Some(resolution.file_index),
                    },
                )
                .await
            }
            // A configured lazy loader that found no catalog entry must not
            // fall back to the first same-model catalog file: upstream
            // `findByDevice` returns undefined and the device stays
            // definition-less. Only an external definition may still match.
            Some(None) => {
                if self.config.prefer_external
                    && !self.config.runtime.external_path.as_os_str().is_empty()
                {
                    self.prepare_with_sources(zh, DefinitionLocator::default(), &["external"])
                        .await
                } else {
                    Err(format!(
                        "no definition for '{}'",
                        zh.model_id().unwrap_or_default()
                    ))
                }
            }
            None => {
                self.prepare_with_locator(zh, DefinitionLocator::default())
                    .await
            }
        }
    }

    /// Prepare a definition with an explicit artifact module file. Kept for
    /// callers that do not know the index; the lazy path uses
    /// [`Self::prepare_with_locator`].
    pub async fn prepare_with_file(
        self: &Arc<Self>,
        zh: &ZhDevice,
        definition_file: Option<&str>,
    ) -> Result<PreparedDefinition, String> {
        self.prepare_with_locator(
            zh,
            DefinitionLocator {
                file: definition_file.map(str::to_owned),
                index: None,
            },
        )
        .await
    }

    /// Prepare a definition addressed by module file and index. The pair is
    /// forwarded to every later converter job for this definition.
    pub async fn prepare_with_locator(
        self: &Arc<Self>,
        zh: &ZhDevice,
        locator: DefinitionLocator,
    ) -> Result<PreparedDefinition, String> {
        let sources: &[&str] = if self.config.prefer_external
            && !self.config.runtime.external_path.as_os_str().is_empty()
        {
            &["external", "package"]
        } else {
            &["package"]
        };
        self.prepare_with_sources(zh, locator, sources).await
    }

    async fn prepare_with_sources(
        self: &Arc<Self>,
        zh: &ZhDevice,
        locator: DefinitionLocator,
        sources: &[&str],
    ) -> Result<PreparedDefinition, String> {
        let model = zh
            .model_id()
            .ok_or_else(|| "device has no modelID".to_owned())?;
        let cache_key = |source: &str| {
            let device_key = if source == "external" {
                zh.ieee_addr()
            } else {
                String::new()
            };
            format!(
                "{source}|{}|{}|{model}|{device_key}",
                locator.file.as_deref().unwrap_or_default(),
                locator
                    .index
                    .map(|index| index.to_string())
                    .unwrap_or_default()
            )
        };
        for source in sources {
            if let Some(cached) = self
                .prepared_cache
                .lock()
                .unwrap()
                .get(&cache_key(source))
                .cloned()
            {
                return Ok(cached);
            }
        }
        let mut last_error = String::new();
        for source in sources {
            let scenario_locator = if *source == "external" {
                DefinitionLocator::default()
            } else {
                locator.clone()
            };
            let mut scenario = self.base_scenario(source, &model, &scenario_locator);
            scenario.insert("id".to_owned(), json!("bridge-prepare"));
            scenario.insert("kind".to_owned(), json!("prepare"));
            scenario.insert("__metadata".to_owned(), json!(true));
            scenario.insert("device".to_owned(), device_spec(zh));
            let outcome = match self
                .dispatch(
                    &format!("prepare:{}", zh.ieee_addr()),
                    Value::Object(scenario),
                )
                .await
            {
                Ok(outcome) => outcome,
                Err(error) => {
                    last_error = error;
                    continue;
                }
            };
            let result = match Self::completed_result(outcome) {
                Ok(result) => result,
                Err(error) => {
                    last_error = error;
                    continue;
                }
            };
            let metadata_value = result.get("result").cloned().unwrap_or(Value::Null);
            let metadata = parse_metadata(&metadata_value)?;
            let definition = build_definition(
                Arc::clone(self),
                source,
                &model,
                &scenario_locator,
                &metadata,
            );
            let prepared = PreparedDefinition {
                definition,
                metadata,
                source: (*source).to_owned(),
                locator: scenario_locator,
                lookup_model: model.clone(),
            };
            if prepared.metadata.static_exposes {
                self.prepared_cache
                    .lock()
                    .unwrap()
                    .insert(cache_key(source), prepared.clone());
            }
            return Ok(prepared);
        }
        Err(if last_error.is_empty() {
            format!("definition not found for '{model}'")
        } else {
            last_error
        })
    }

    /// Whether the fingerprint resolver selected a white-label overlay.
    pub fn is_white_label(&self, zh: &ZhDevice) -> bool {
        self.lazy
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|lazy| lazy.resolve(&device_profile(zh)))
            .is_some_and(|resolution| resolution.white_label)
    }

    /// Emit the selected definition identity (file/index/model/vendor/
    /// white-label/fingerprint) for diagnostics. Operational level only; no
    /// payload/state is included.
    pub fn record_definition_identity(&self, zh: &ZhDevice, prepared: &PreparedDefinition) {
        let white_label = self.is_white_label(zh);
        crate::util::hil_evidence::definition_identity(
            &zh.ieee_addr(),
            prepared.locator.file.as_deref(),
            prepared.locator.index,
            &prepared.metadata.model,
            &prepared.metadata.vendor,
            white_label,
            &json!({
                "model": zh.model_id(),
                "manufacturer": zh.manufacturer_name(),
                "manufacturerID": zh.manufacturer_id(),
                "type": format!("{:?}", zh.r#type()),
                "powerSource": zh.power_source(),
                "applicationVersion": zh.application_version(),
                "stackVersion": zh.stack_version(),
                "hardwareVersion": zh.hardware_version(),
                "zclVersion": zh.zcl_version(),
                "dateCode": zh.date_code(),
                "softwareBuildID": zh.software_build_id(),
                "endpoints": zh
                    .endpoints()
                    .iter()
                    .map(|endpoint| json!({
                        "id": endpoint.ID,
                        "profileID": *endpoint.profile_id.lock().unwrap(),
                        "deviceID": *endpoint.device_id.lock().unwrap(),
                        "inputClusters": *endpoint.input_clusters.lock().unwrap(),
                        "outputClusters": *endpoint.output_clusters.lock().unwrap(),
                    }))
                    .collect::<Vec<_>>(),
            }),
        );
    }

    /// Prepare every paired device and register the adapter definitions in the
    /// existing registry. Unsupported devices remain definition-less, matching
    /// the upstream not-found fallback.
    pub async fn prepare_and_register(self: &Arc<Self>, zigbee: &Arc<Zigbee>) -> usize {
        match self.rebuild_registry(zigbee).await {
            Ok(registered) => registered,
            Err(error) => {
                zigbee.logger().lock().unwrap().debug(
                    &format!("Converter registry rebuild failed: {error}"),
                    "z2m",
                );
                0
            }
        }
    }

    /// Cancel all work and timers owned by a device. Non-blocking and safe to
    /// call from the bridge loop; the worker polls the shared cancel set.
    pub fn cancel_device(&self, device: impl Into<String>) -> CancelDeviceStatus {
        self.runtime.lock().unwrap().cancel_device(device)
    }

    /// Runtime gauges used by MEM-001/HIL evidence. This is a read-only
    /// snapshot; it does not alter scheduling.
    pub fn runtime_snapshot(&self) -> Option<RuntimeSnapshot> {
        Some(self.runtime.lock().unwrap().snapshot())
    }

    pub async fn from_zigbee(
        &self,
        source: &str,
        model: &str,
        locator: &DefinitionLocator,
        data: ConvertData,
        publish: PublishCallback,
        options: Value,
        meta: ConvertMeta,
    ) -> Result<(Option<Value>, converter_runtime::JobMetrics), String> {
        crate::util::hil_evidence::converter_call(&data.device.ieee_addr(), "fromZigbee", None);
        let mut scenario = self.base_scenario(source, model, locator);
        scenario.insert("id".to_owned(), json!("bridge-from-zigbee"));
        scenario.insert("kind".to_owned(), json!("fromZigbee"));
        scenario.insert("device".to_owned(), device_spec(&data.device));
        scenario.insert("endpointId".to_owned(), json!(data.endpoint.ID));
        scenario.insert(
            "msg".to_owned(),
            json!({
                "type": data.r#type,
                "cluster": data.cluster,
                "data": data.data,
                "linkquality": data.linkquality,
                "meta": data.meta,
                "groupID": data.group_id,
            }),
        );
        scenario.insert("state".to_owned(), meta.state);
        scenario.insert("options".to_owned(), options);
        let outcome = self
            .dispatch(&data.device.ieee_addr(), Value::Object(scenario))
            .await?;
        let metrics = outcome.metrics.clone();
        let result = Self::completed_result(outcome)?;
        let converted = result.get("result").cloned().unwrap_or(Value::Null);
        // `published` is the merged result for fromZigbee; Receive publishes
        // the return value, so only direct publish callbacks would use this.
        let _ = publish;
        Ok((
            if converted.is_null() {
                None
            } else {
                Some(converted)
            },
            metrics,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn to_zigbee(
        &self,
        source: &str,
        model: &str,
        locator: &DefinitionLocator,
        kind: &str,
        target: ToTarget,
        key: String,
        value: Value,
        meta: ToMeta,
    ) -> Result<(ToZigbeeResult, converter_runtime::JobMetrics), String> {
        let target_ieee = match &target {
            ToTarget::Endpoint(endpoint) => endpoint.device_ieee_address.lock().unwrap().clone(),
            ToTarget::Group(_) => "group".to_owned(),
        };
        crate::util::hil_evidence::converter_call(&target_ieee, kind, Some(&key));
        let endpoint = match &target {
            ToTarget::Endpoint(endpoint) => endpoint.clone(),
            ToTarget::Group(_) => {
                return Err(
                    "offline converter runtime does not execute group converters yet".to_owned(),
                );
            }
        };
        let device = meta
            .device
            .clone()
            .map(|device| device_spec(&device))
            .unwrap_or_else(|| endpoint_device_spec(&endpoint));
        let mut scenario = self.base_scenario(source, model, locator);
        scenario.insert("id".to_owned(), json!("bridge-to-zigbee"));
        scenario.insert("kind".to_owned(), json!(kind));
        scenario.insert("device".to_owned(), device);
        scenario.insert("endpointId".to_owned(), json!(endpoint.ID));
        scenario.insert("key".to_owned(), json!(key));
        scenario.insert("value".to_owned(), value);
        scenario.insert("state".to_owned(), meta.state.clone());
        scenario.insert("options".to_owned(), meta.options.clone());
        scenario.insert("message".to_owned(), meta.message.clone());
        if let Some(name) = &meta.endpoint_name {
            scenario.insert("endpointName".to_owned(), json!(name));
        }
        let device_key = endpoint.device_ieee_address.lock().unwrap().clone();
        let outcome = self.dispatch(&device_key, Value::Object(scenario)).await?;
        let metrics = outcome.metrics.clone();
        let result = Self::completed_result(outcome)?;
        if let Some(published) = result.get("published").and_then(Value::as_array) {
            for payload in published {
                if let Some(publish) = &meta.publish {
                    publish(payload.clone()).await;
                }
            }
        }
        let converted = result.get("result").cloned().unwrap_or(Value::Null);
        let converted = if converted.is_null() {
            ToZigbeeResult::default()
        } else {
            ToZigbeeResult {
                state: converted.get("state").cloned(),
                members_state: converted.get("membersState").cloned(),
            }
        };
        Ok((converted, metrics))
    }

    pub async fn configure(
        &self,
        source: &str,
        model: &str,
        locator: &DefinitionLocator,
        device: Arc<ZhDevice>,
    ) -> Result<converter_runtime::JobMetrics, String> {
        crate::util::hil_evidence::converter_call(&device.ieee_addr(), "configure", None);
        let mut scenario = self.base_scenario(source, model, locator);
        scenario.insert("id".to_owned(), json!("bridge-configure"));
        scenario.insert("kind".to_owned(), json!("configure"));
        scenario.insert("device".to_owned(), device_spec(&device));
        let outcome = self
            .dispatch(&device.ieee_addr(), Value::Object(scenario))
            .await?;
        let metrics = outcome.metrics.clone();
        Self::completed_result(outcome)?;
        Ok(metrics)
    }

    pub async fn on_event(
        &self,
        source: &str,
        model: &str,
        locator: &DefinitionLocator,
        device: Arc<ZhDevice>,
        event: OnEventEvent,
    ) -> Result<(), String> {
        crate::util::hil_evidence::converter_call(&device.ieee_addr(), "onEvent", None);
        let (event_type, status) = match &event {
            OnEventEvent::Start(_) => ("start", None),
            OnEventEvent::DeviceJoined(_) => ("deviceJoined", None),
            OnEventEvent::DeviceInterview { status, .. } => {
                ("deviceInterview", Some(status.clone()))
            }
            OnEventEvent::DeviceAnnounce(_) => ("deviceAnnounce", None),
            OnEventEvent::DeviceNetworkAddressChanged(_) => ("deviceNetworkAddressChanged", None),
            OnEventEvent::DeviceOptionsChanged { .. } => ("deviceOptionsChanged", None),
            OnEventEvent::Stop { .. } => ("stop", None),
        };
        let mut scenario = self.base_scenario(source, model, locator);
        scenario.insert("id".to_owned(), json!("bridge-on-event"));
        scenario.insert("kind".to_owned(), json!("onEvent"));
        scenario.insert("eventType".to_owned(), json!(event_type));
        if let Some(status) = status {
            scenario.insert("status".to_owned(), json!(status));
        }
        scenario.insert("device".to_owned(), device_spec(&device));
        let outcome = self
            .dispatch(&device.ieee_addr(), Value::Object(scenario))
            .await?;
        Self::completed_result(outcome).map(|_| ())
    }

    /// Ensure a newly paired device's module closure and prepare its definition
    /// through the same runtime. Cache/network work happens off the reactor.
    pub async fn pair_device(
        self: &Arc<Self>,
        zh: &ZhDevice,
    ) -> Result<PreparedDefinition, String> {
        let lazy = self
            .lazy
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "lazy loader not configured".to_owned())?;
        let fetcher = self
            .lazy_fetcher
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "lazy fetcher not configured".to_owned())?;
        let root = self
            .runtime_root
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "runtime root not configured".to_owned())?;
        let profile = device_profile(zh);
        let has_catalog_definition = lazy.resolve(&profile).is_some();
        let lazy_for_task = Arc::clone(&lazy);
        let device = tokio::task::spawn_blocking(move || {
            let device = lazy_for_task.load_device(&profile, fetcher.as_ref(), true)?;
            lazy_for_task.materialize_modules(&device.modules, &root)?;
            Ok::<_, converter_artifact::ArtifactError>(device)
        })
        .await
        .map_err(|error| format!("pairing task: {error}"))?;
        match device {
            Ok(device) => {
                self.prepare_with_locator(
                    zh,
                    DefinitionLocator {
                        file: Some(runtime_definition_file(&device.file)),
                        index: Some(device.index),
                    },
                )
                .await
            }
            // A device that only exists in an external converter has no
            // catalog module to fetch; let the external source match it.
            Err(error) if !has_catalog_definition => self
                .prepare(zh)
                .await
                .map_err(|external| format!("{error}; {external}")),
            Err(error) => Err(error.to_string()),
        }
    }

    /// Stop the old worker, fail pending work explicitly and create a fresh
    /// realm. Returns `TimedOut` without creating a second runtime when the old
    /// worker cannot be stopped.
    pub async fn restart(self: &Arc<Self>) -> Result<ShutdownStatus, String> {
        self.abort_tasks();
        self.fail_pending("converter runtime restarted");
        let runtime = Arc::clone(&self.runtime);
        let timeout = self.config.runtime.shutdown_timeout;
        let status = tokio::task::spawn_blocking(move || {
            runtime.lock().unwrap().shutdown_with_timeout(timeout)
        })
        .await
        .map_err(|error| format!("converter shutdown task: {error}"))?;
        if status == ShutdownStatus::TimedOut {
            return Ok(status);
        }
        let runtime_config = self.config.runtime.clone();
        let fresh = tokio::task::spawn_blocking(move || ConverterRuntime::new(runtime_config))
            .await
            .map_err(|error| format!("converter restart task: {error}"))??;
        *self.runtime.lock().unwrap() = fresh;
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.install_channels()?;
        Ok(ShutdownStatus::Stopped)
    }

    /// Bounded bridge shutdown: fail waiting requests, stop the worker and
    /// abort the forwarding tasks.
    pub async fn shutdown(&self) {
        self.abort_tasks();
        self.fail_pending("converter runtime stopped");
        let runtime = Arc::clone(&self.runtime);
        let timeout = self.config.runtime.shutdown_timeout;
        let _ = tokio::task::spawn_blocking(move || {
            runtime.lock().unwrap().shutdown_with_timeout(timeout)
        })
        .await;
        self.generation.fetch_add(1, Ordering::AcqRel);
    }
}

fn runtime_definition_file(path: &str) -> String {
    path.trim_start_matches("dist/")
        .trim_start_matches("devices/")
        .to_owned()
}

pub fn device_profile(zh: &ZhDevice) -> DeviceProfile {
    DeviceProfile {
        ieee_addr: Some(zh.ieee_addr()),
        r#type: match zh.r#type() {
            zigbee_apiarist::controller::database::DeviceType::Router => DeviceType::Router,
            zigbee_apiarist::controller::database::DeviceType::EndDevice => DeviceType::EndDevice,
            zigbee_apiarist::controller::database::DeviceType::Coordinator => {
                DeviceType::Coordinator
            }
            _ => DeviceType::Unknown,
        },
        model_id: zh.model_id(),
        manufacturer_name: zh.manufacturer_name(),
        manufacturer_id: zh.manufacturer_id().map(u32::from),
        power_source: zh.power_source(),
        application_version: zh.application_version().map(|value| value as u32),
        stack_version: zh.stack_version().map(|value| value as u32),
        hardware_version: zh.hardware_version().map(|value| value as u32),
        zcl_version: zh.zcl_version().map(|value| value as u32),
        date_code: zh.date_code(),
        software_build_id: zh.software_build_id(),
        endpoints: zh
            .endpoints()
            .iter()
            .map(|endpoint| DeviceEndpoint {
                id: Some(endpoint.ID),
                profile_id: *endpoint.profile_id.lock().unwrap(),
                device_id: *endpoint.device_id.lock().unwrap(),
                input_clusters: endpoint.input_clusters.lock().unwrap().clone(),
                output_clusters: endpoint.output_clusters.lock().unwrap().clone(),
            })
            .collect(),
    }
}

pub fn device_spec(zh: &ZhDevice) -> Value {
    let endpoints: Vec<Value> = zh
        .endpoints()
        .iter()
        .map(|endpoint| {
            let mut value = json!({
                "id": endpoint.ID,
                "inputClusters": endpoint.input_clusters.lock().unwrap().clone(),
                "outputClusters": endpoint.output_clusters.lock().unwrap().clone(),
                "clusters": endpoint.clusters.lock().unwrap().clone(),
            });
            if let Some(profile_id) = *endpoint.profile_id.lock().unwrap() {
                value["profileID"] = json!(profile_id);
            }
            if let Some(device_id) = *endpoint.device_id.lock().unwrap() {
                value["deviceID"] = json!(device_id);
            }
            value
        })
        .collect();
    let mut spec = json!({
        "ieeeAddr": zh.ieee_addr(),
        "networkAddress": zh.network_address(),
        "modelID": zh.model_id(),
        "manufacturerName": zh.manufacturer_name(),
        "type": zh.r#type().as_str(),
        "interviewState": zh.interview_state().as_str(),
        "skipDefaultResponse": zh.skip_default_response(),
        "genBasic": zh.gen_basic(),
        "endpoints": endpoints,
    });
    if let Some(value) = zh.manufacturer_id() {
        spec["manufacturerID"] = json!(value);
    }
    if let Some(value) = zh.power_source() {
        spec["powerSource"] = json!(value);
    }
    if let Some(value) = zh.application_version() {
        spec["applicationVersion"] = json!(value);
    }
    if let Some(value) = zh.stack_version() {
        spec["stackVersion"] = json!(value);
    }
    if let Some(value) = zh.hardware_version() {
        spec["hardwareVersion"] = json!(value);
    }
    if let Some(value) = zh.zcl_version() {
        spec["zclVersion"] = json!(value);
    }
    if let Some(value) = zh.date_code() {
        spec["dateCode"] = json!(value);
    }
    if let Some(value) = zh.software_build_id() {
        spec["softwareBuildID"] = json!(value);
    }
    if let Some(value) = zh.last_seen() {
        spec["lastSeen"] = json!(value);
    }
    if let Some(value) = zh.linkquality() {
        spec["linkquality"] = json!(value);
    }
    if let Some(value) = zh.checkin_interval() {
        spec["checkinInterval"] = json!(value);
    }
    spec
}

fn endpoint_device_spec(endpoint: &ZhEndpoint) -> Value {
    let mut endpoint_value = json!({
        "id": endpoint.ID,
        "inputClusters": endpoint.input_clusters.lock().unwrap().clone(),
        "outputClusters": endpoint.output_clusters.lock().unwrap().clone(),
        "clusters": endpoint.clusters.lock().unwrap().clone(),
    });
    if let Some(profile_id) = *endpoint.profile_id.lock().unwrap() {
        endpoint_value["profileID"] = json!(profile_id);
    }
    if let Some(device_id) = *endpoint.device_id.lock().unwrap() {
        endpoint_value["deviceID"] = json!(device_id);
    }
    json!({
        "ieeeAddr": endpoint.device_ieee_address.lock().unwrap().clone(),
        "networkAddress": *endpoint.device_network_address.lock().unwrap(),
        "endpoints": [endpoint_value],
    })
}

fn string_array(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn parse_metadata(value: &Value) -> Result<DefinitionMetadata, String> {
    let model = value
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if model.is_empty() {
        return Err("converter definition has no model".to_owned());
    }
    let endpoint = value
        .get("endpoint")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter_map(|(name, id)| id.as_u64().map(|id| (name.clone(), id as u8)))
                .collect()
        })
        .unwrap_or_default();
    let from_zigbee = value
        .get("fromZigbee")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    let cluster = entry.get("cluster")?.as_str()?.to_owned();
                    Some((cluster, string_array(entry.get("type"))))
                })
                .collect()
        })
        .unwrap_or_default();
    let to_zigbee = value
        .get("toZigbee")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| string_array(entry.get("key")))
                .filter(|keys| !keys.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let exposes = value
        .get("exposes")
        .and_then(Value::as_array)
        .map(|items| items.iter().map(Expose::from_json).collect())
        .unwrap_or_default();
    let meta = value.get("meta").cloned().unwrap_or(Value::Null);
    Ok(DefinitionMetadata {
        model,
        vendor: value
            .get("vendor")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        description: value
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        zigbee_model: string_array(value.get("zigbeeModel")),
        endpoint,
        version: value
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("0.0.0")
            .to_string(),
        from_zigbee,
        to_zigbee,
        has_configure: value
            .get("hasConfigure")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        has_on_event: value
            .get("hasOnEvent")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        exposes,
        static_exposes: value
            .get("staticExposes")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        meta,
    })
}

fn build_definition(
    dispatcher: Arc<ConverterDispatcher>,
    source: &str,
    model: &str,
    locator: &DefinitionLocator,
    metadata: &DefinitionMetadata,
) -> DefinitionRef {
    let mut definition = Definition::new(&metadata.model, &metadata.vendor, &metadata.description);
    definition.version = metadata.version.clone();
    definition.endpoint = metadata.endpoint.clone();
    definition.zigbee_model = metadata.zigbee_model.clone();
    definition.exposes = Exposes::Static(metadata.exposes.clone());
    definition.meta = metadata.meta.clone();
    if definition.zigbee_model.is_empty() {
        // Fingerprint-only definitions are not indexed by the R1 registry;
        // the lookup key keeps such devices resolvable in the offline stage.
        definition.zigbee_model.push(model.to_owned());
    }

    for (cluster, types) in &metadata.from_zigbee {
        let dispatcher = Arc::clone(&dispatcher);
        let source = source.to_owned();
        let model = model.to_owned();
        let locator = locator.clone();
        let cluster = cluster.clone();
        let types = types.clone();
        definition.from_zigbee.push(FromZigbeeConverter {
            cluster: cluster.clone(),
            types: types.clone(),
            convert: Arc::new(move |_definition, data, publish, options, meta| {
                let dispatcher = Arc::clone(&dispatcher);
                let source = source.clone();
                let model = model.clone();
                let locator = locator.clone();
                Box::pin(async move {
                    dispatcher
                        .from_zigbee(&source, &model, &locator, data, publish, options, meta)
                        .await
                        .map(|(converted, _)| converted)
                })
            }),
        });
    }

    for keys in &metadata.to_zigbee {
        let dispatcher = Arc::clone(&dispatcher);
        let source = source.to_owned();
        let model = model.to_owned();
        let locator = locator.clone();
        let keys = keys.clone();
        definition.to_zigbee.push(ToZigbeeConverter {
            key: keys,
            endpoints: None,
            convert_set: Some(Arc::new({
                let dispatcher = Arc::clone(&dispatcher);
                let source = source.clone();
                let model = model.clone();
                let locator = locator.clone();
                move |target, key, value, meta| {
                    let dispatcher = Arc::clone(&dispatcher);
                    let source = source.clone();
                    let model = model.clone();
                    let locator = locator.clone();
                    Box::pin(async move {
                        dispatcher
                            .to_zigbee(&source, &model, &locator, "set", target, key, value, meta)
                            .await
                            .map(|(result, _)| result)
                    })
                }
            })),
            convert_get: Some(Arc::new({
                let dispatcher = Arc::clone(&dispatcher);
                let source = source.clone();
                let model = model.clone();
                move |target, key, value, meta| {
                    let dispatcher = Arc::clone(&dispatcher);
                    let source = source.clone();
                    let model = model.clone();
                    let locator = locator.clone();
                    Box::pin(async move {
                        dispatcher
                            .to_zigbee(&source, &model, &locator, "get", target, key, value, meta)
                            .await
                            .map(|(result, _)| result)
                    })
                }
            })),
        });
    }

    if metadata.has_configure {
        let dispatcher = Arc::clone(&dispatcher);
        let source = source.to_owned();
        let model = model.to_owned();
        let locator = locator.clone();
        definition.configure = Some(Arc::new(move |device, _coordinator, _definition| {
            let dispatcher = Arc::clone(&dispatcher);
            let source = source.clone();
            let model = model.clone();
            let locator = locator.clone();
            Box::pin(async move {
                dispatcher
                    .configure(&source, &model, &locator, device)
                    .await
                    .map(|_| ())
            })
        }));
    }

    if metadata.has_on_event {
        let dispatcher = Arc::clone(&dispatcher);
        let source = source.to_owned();
        let model = model.to_owned();
        let locator = locator.clone();
        definition.on_event.push(Arc::new(move |event| {
            let dispatcher = Arc::clone(&dispatcher);
            let source = source.clone();
            let model = model.clone();
            let locator = locator.clone();
            let device = match &event {
                OnEventEvent::Start(data)
                | OnEventEvent::DeviceJoined(data)
                | OnEventEvent::DeviceInterview { data, .. }
                | OnEventEvent::DeviceAnnounce(data)
                | OnEventEvent::DeviceNetworkAddressChanged(data)
                | OnEventEvent::DeviceOptionsChanged { data, .. } => Some(data.device.clone()),
                OnEventEvent::Stop { .. } => None,
            };
            Box::pin(async move {
                let Some(device) = device else {
                    return Ok(());
                };
                dispatcher
                    .on_event(&source, &model, &locator, device, event)
                    .await
            })
        }));
    }

    Arc::new(definition)
}

/// Deliver a host result to the runtime, retrying only on transient response
/// backpressure. Interview responses arrive from a detached task, so the same
/// delivery path is shared by the serial host loop and the interview lane.
async fn respond_host(
    runtime: &Arc<Mutex<ConverterRuntime>>,
    request: &HostRequest,
    result: HostResult,
) {
    let evidence = match &result {
        HostResult::Ok(value) => value.clone(),
        HostResult::Err(error) => json!({"error": error}),
    };
    crate::util::hil_evidence::host_result(&request.device, request.correlation_id, &evidence);
    let mut retries = 0;
    loop {
        let status = {
            let runtime = runtime.lock().unwrap();
            runtime.respond(request.correlation_id, result.clone())
        };
        match status {
            converter_runtime::RespondStatus::Delivered
            | converter_runtime::RespondStatus::Closed => break,
            converter_runtime::RespondStatus::Backpressure => {
                retries += 1;
                if retries > 10_000 {
                    eprintln!(
                        "[converter] response backpressure persisted for correlation {}",
                        request.correlation_id
                    );
                    break;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        }
    }
}
