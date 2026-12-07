// Original: .upstream/zigbee2mqtt/lib/extension/otaUpdate.ts
// Upstream revision: zigbee2mqtt 2.14.3 (3c841fdf).
//
// Offline OTA orchestration for the Rust bridge. The Zigbee/state-machine part
// lives in `zigbee-apiarist` (`controller/model/device.rs` and
// `controller/helpers/ota.rs`); this extension owns the MQTT API, index and
// firmware retrieval, settings gate and published state.
//
// Safety decisions (docs/ota-port-plan.md §0):
// - `advanced.enable_ota` defaults to false; every request then returns an
//   explicit disabled error and no device/network work happens.
// - While disabled there are no automatic checks and never an automatic
//   update or downgrade.
// - A stale `updating` state is cleared on start; OTA is never resumed
//   automatically after a restart or link loss.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use zigbee_apiarist::controller::helpers::ota::{
    self, parse_ota_firmware, parse_ota_index, OtaCurrentImage, OtaDataSettings, OtaExtraMetas,
    OtaFirmware, OtaImage, OtaImageMeta, OtaSource, ZIGBEE_OTA_LATEST_URL, ZIGBEE_OTA_PREVIOUS_URL,
};
use zigbee_apiarist::controller::model::endpoint::{Endpoint, Options};
use zigbee_apiarist::controller::tstype::SendPolicy;

use crate::converter::http::HttpsFetcher;
use crate::extension::extension::{Extension, ExtensionContext, ExtensionFuture};
use crate::model::entity::Entity;
use crate::model::Device;
use crate::mqtt::MqttPublishOptions;
use crate::util::data;
use crate::util::stringify::stringify;
use crate::util::utils;

const NS: &str = "z2m:ota";
const MAX_INDEX_BYTES: u64 = 4 * 1024 * 1024;
/// Routerich has limited RAM/overlay. Firmware is streamed to disk and this
/// cap also bounds the image parser; larger images are rejected explicitly.
const MAX_FIRMWARE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_FIRMWARE_FILES: usize = 8;
const FREE_SPACE_HEADROOM: u64 = 4 * 1024 * 1024;
const ANNOUNCE_TIMEOUT: Duration = Duration::from_secs(120);
const REINTERVIEW_DELAY: Duration = Duration::from_secs(5);

/// Per-device `deviceAnnounce` waiters. Registration happens before the OTA
/// transfer, so an announce that arrives before or between
/// `upgradeEndResponse` and the wait is not lost. `notify_one` stores a permit
/// when nobody is currently awaiting.
#[derive(Default)]
struct AnnounceWaiters {
    waiters: Mutex<HashMap<String, Arc<tokio::sync::Notify>>>,
}

impl AnnounceWaiters {
    fn register(&self, ieee: &str) -> Arc<tokio::sync::Notify> {
        self.waiters
            .lock()
            .unwrap()
            .entry(ieee.to_string())
            .or_insert_with(|| Arc::new(tokio::sync::Notify::new()))
            .clone()
    }

    fn signal(&self, ieee: &str) {
        if let Some(notify) = self.waiters.lock().unwrap().get(ieee) {
            notify.notify_one();
        }
    }

    fn remove(&self, ieee: &str) {
        self.waiters.lock().unwrap().remove(ieee);
    }

    async fn wait(
        &self,
        ieee: &str,
        notify: Arc<tokio::sync::Notify>,
        timeout: Duration,
    ) -> Result<(), String> {
        let timed_out = tokio::time::timeout(timeout, notify.notified())
            .await
            .is_err();
        self.remove(ieee);
        if timed_out {
            Err(format!(
                "Device {ieee} did not announce after the OTA transfer; firmware state is unverified"
            ))
        } else {
            Ok(())
        }
    }
}

pub struct OtaUpdate {
    context: ExtensionContext,
    request_regex: regex::Regex,
    in_progress: Mutex<HashSet<String>>,
    last_checked: Mutex<HashMap<String, u64>>,
    announce_waiters: AnnounceWaiters,
    abort_flags: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// Bounded number of concurrent firmware transfers. The Zigbee event loop
    /// keeps serving reports and MQTT while at most this many run.
    update_slots: tokio::sync::Semaphore,
    stop: Arc<AtomicBool>,
}

impl OtaUpdate {
    pub fn new(context: ExtensionContext) -> Arc<Self> {
        let base = context.settings_value()["mqtt"]["base_topic"]
            .as_str()
            .unwrap_or("zigbee2mqtt")
            .to_string();
        Arc::new(Self {
            request_regex: regex::Regex::new(&format!(
                "(?i)^{}/bridge/request/device/ota_update/(update|check|schedule|unschedule)/?(downgrade|abort)?$",
                regex::escape(&base)
            ))
            .expect("valid OTA request regex"),
            context,
            in_progress: Mutex::new(HashSet::new()),
            last_checked: Mutex::new(HashMap::new()),
            announce_waiters: AnnounceWaiters::default(),
            abort_flags: Mutex::new(HashMap::new()),
            update_slots: tokio::sync::Semaphore::new(2),
            stop: Arc::new(AtomicBool::new(false)),
        })
    }

    fn enabled(&self) -> bool {
        self.context.settings_value()["advanced"]["enable_ota"]
            .as_bool()
            .unwrap_or(false)
    }

    fn settings_ota(&self) -> Value {
        self.context.settings_value()["ota"].clone()
    }

    fn resolve_device(&self, id: &str) -> Option<Arc<Device>> {
        let entity = self.context.zigbee.resolve_entity(id)?;
        if !entity.is_device() {
            return None;
        }
        self.context
            .zigbee
            .resolve_device(&entity.entity_id().key())
    }

    fn ota_supported(device: &Device) -> bool {
        device.resolve_definition(false);
        device
            .definition()
            .and_then(|definition| definition.ota.clone())
            .is_some_and(|ota| ota != Value::Bool(false))
    }

    fn is_coordinator(device: &Device) -> bool {
        device.zh.r#type() == zigbee_apiarist::controller::database::DeviceType::Coordinator
    }

    fn try_acquire_update_slot(&self) -> Result<tokio::sync::SemaphorePermit<'_>, String> {
        self.update_slots.try_acquire().map_err(|_| {
            "Too many OTA updates are already in progress (bounded concurrency)".to_owned()
        })
    }

    /// Post-update work shared by operator and scheduled updates. The caller
    /// has already observed `deviceAnnounce` (registered before the transfer),
    /// so a timeout must not be treated as success.
    async fn after_successful_update(&self, device: &Arc<Device>, to: &OtaCurrentImage) {
        self.clear_progress_and_remaining(device);
        self.publish_update(
            device,
            "",
            Some(&zigbee_apiarist::controller::helpers::ota::OtaCheckResult {
                available: false,
                current: to.clone(),
                available_meta: None,
            }),
            None,
            None,
        )
        .await;

        let configured = {
            let mut meta = device.zh.meta.lock().unwrap();
            meta.as_object_mut()
                .and_then(|object| object.remove("configured"))
                .is_some()
        };
        if configured {
            device.zh.save(true);
        }
        let device = device.clone();
        let bus = self.context.event_bus.clone();
        let logger = self.context.logger.clone();
        tokio::spawn(async move {
            tokio::time::sleep(REINTERVIEW_DELAY).await;
            if let Err(error) = device.re_interview(bus, true).await {
                logger
                    .lock()
                    .unwrap()
                    .error(&format!("{error}. Re-try manually after some time."), NS);
            }
        });
    }

    fn clear_progress_and_remaining(&self, device: &Arc<Device>) {
        let id = device.entity_id();
        self.context
            .state
            .lock()
            .unwrap()
            .mutate_cached(&id, |value| {
                let Some(update) = value.get_mut("update").and_then(Value::as_object_mut) else {
                    return;
                };
                update.remove("progress");
                update.remove("remaining");
            });
    }

    async fn publish_update(
        &self,
        device: &Arc<Device>,
        state: &str,
        check: Option<&zigbee_apiarist::controller::helpers::ota::OtaCheckResult>,
        progress: Option<u32>,
        remaining: Option<u64>,
    ) {
        let existing = self.context.state.lock().unwrap().get(&device.entity_id());
        let existing_update = existing.get("update").cloned().unwrap_or_else(|| json!({}));
        let update = build_update_payload(&existing_update, state, check, progress, remaining);
        (self.context.publish_entity_state)(
            device.clone() as Arc<dyn Entity>,
            json!({"update": update}),
            None,
        )
        .await;
    }

    async fn publish_error(&self, topic: &str, message: &Value, error: &str) {
        let response = utils::get_response(message, json!({}), Some(error.to_string()));
        self.context
            .mqtt
            .lock()
            .await
            .publish(topic, stringify(&response), MqttPublishOptions::default())
            .await;
    }

    async fn publish_response(&self, topic: &str, message: &Value, data: Value) {
        let response = utils::get_response(message, data, None);
        self.context
            .mqtt
            .lock()
            .await
            .publish(topic, stringify(&response), MqttPublishOptions::default())
            .await;
    }

    fn ota_dir(&self) -> PathBuf {
        data::join_path("ota")
    }

    /// Check that `path` stays inside the data directory.
    fn local_path(&self, file: &str) -> Result<PathBuf, String> {
        let root = data::get_path();
        let path = PathBuf::from(file);
        let path = if path.is_absolute() {
            path
        } else {
            root.join(path)
        };
        let canonical_root = root
            .canonicalize()
            .map_err(|error| format!("Invalid data directory: {error}"))?;
        let canonical = path
            .canonicalize()
            .map_err(|error| format!("Invalid OTA file '{}': {error}", path.display()))?;
        if !canonical.starts_with(&canonical_root) {
            return Err(format!(
                "OTA file '{}' is outside the data directory",
                path.display()
            ));
        }
        Ok(canonical)
    }

    fn is_remote(url: &str) -> bool {
        url.starts_with("https://")
    }

    async fn fetch_remote(url: String, max_bytes: u64) -> Result<Vec<u8>, String> {
        tokio::task::spawn_blocking(move || {
            let client = HttpsFetcher::for_url(&url, max_bytes, Duration::from_secs(30))?;
            client
                .fetch_absolute(&url)
                .map_err(|error| format!("{error:?}"))
        })
        .await
        .map_err(|error| error.to_string())?
    }

    async fn read_index_value(&self, url: &str) -> Result<Value, String> {
        let mut value = if Self::is_remote(url) {
            let bytes = Self::fetch_remote(url.to_string(), MAX_INDEX_BYTES).await?;
            serde_json::from_slice(&bytes)
                .map_err(|error| format!("Invalid OTA index from '{url}': {error}"))?
        } else {
            let path = self.local_path(url)?;
            let metadata = std::fs::metadata(&path)
                .map_err(|error| format!("Invalid OTA index '{}': {error}", path.display()))?;
            if metadata.len() > MAX_INDEX_BYTES {
                return Err(format!("OTA index '{}' is too large", path.display()));
            }
            let bytes = std::fs::read(&path)
                .map_err(|error| format!("Invalid OTA index '{}': {error}", path.display()))?;
            serde_json::from_slice(&bytes)
                .map_err(|error| format!("Invalid OTA index '{}': {error}", path.display()))?
        };
        self.fill_missing_index_fields(&mut value)?;
        Ok(value)
    }

    /// Upstream fills `imageType`/`manufacturerCode`/`fileVersion` from a
    /// local firmware file when an override index omits them (`ota.ts:200-218`).
    fn fill_missing_index_fields(&self, value: &mut Value) -> Result<(), String> {
        let Some(entries) = value.as_array_mut() else {
            return Err("OTA index must be an array".to_owned());
        };
        for entry in entries {
            let Some(object) = entry.as_object_mut() else {
                continue;
            };
            let missing = ["manufacturerCode", "imageType", "fileVersion"]
                .iter()
                .any(|key| object.get(*key).is_none());
            if !missing {
                continue;
            }
            let Some(url) = object.get("url").and_then(Value::as_str).map(str::to_owned) else {
                continue;
            };
            if Self::is_remote(&url) {
                continue;
            }
            let path = self.local_path(&url)?;
            let sha512 = object
                .get("sha512")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let firmware = OtaFirmware::from_file(&path, sha512.as_deref())?;
            let image = parse_ota_firmware(firmware)?;
            object
                .entry("manufacturerCode".to_owned())
                .or_insert_with(|| json!(image.header.manufacturer_code));
            object
                .entry("imageType".to_owned())
                .or_insert_with(|| json!(image.header.image_type));
            object
                .entry("fileVersion".to_owned())
                .or_insert_with(|| json!(image.header.file_version));
        }
        Ok(())
    }

    async fn load_index(&self, source: &OtaSource) -> Result<Vec<OtaImageMeta>, String> {
        let main_url = match &source.url {
            Some(url) => {
                if !url.ends_with(".json") {
                    return Err(format!(
                        "OTA index URL '{url}' must end with '.json' (use the update action for a firmware file)"
                    ));
                }
                url.clone()
            }
            None => {
                if source.downgrade {
                    ZIGBEE_OTA_PREVIOUS_URL.to_owned()
                } else {
                    ZIGBEE_OTA_LATEST_URL.to_owned()
                }
            }
        };

        let override_location = self
            .settings_ota()
            .get("zigbee_ota_override_index_location")
            .and_then(Value::as_str)
            .map(str::to_owned);

        let main = self.read_index_value(&main_url).await;
        let Some(override_location) = override_location else {
            return parse_ota_index(&main?);
        };

        let local = self.read_index_value(&override_location).await?;
        let mut local = parse_ota_index(&local)?;
        match main {
            Ok(main) => {
                local.extend(parse_ota_index(&main)?);
            }
            Err(error) => {
                // Upstream keeps the override index when the main index is
                // unreachable (`ota.ts:233-237`).
                self.context.logger.lock().unwrap().info(
                    &format!("Failed to download main OTA index, only override index is loaded ({error})"),
                    NS,
                );
            }
        }
        Ok(local)
    }

    async fn load_firmware(&self, url: &str, sha512: Option<&str>) -> Result<OtaImage, String> {
        if Self::is_remote(url) {
            let directory = self.ota_dir();
            std::fs::create_dir_all(&directory)
                .map_err(|error| format!("Failed to create OTA directory: {error}"))?;
            // The exact size is only known after the response headers; require
            // room for the maximum accepted image up front so a download can
            // never fill the overlay.
            let needed = MAX_FIRMWARE_BYTES + FREE_SPACE_HEADROOM;
            let free = free_space(&directory).unwrap_or(u64::MAX);
            if free < needed {
                return Err(format!(
                    "Not enough free space for OTA image (need {needed} bytes, have {free})"
                ));
            }
            let name = format!(
                "download-{}.ota",
                zigbee_apiarist::utils::datetime::now_ms()
            );
            let path = directory.join(name);
            let temporary = path.with_extension("tmp");
            let url = url.to_string();
            let download_path = temporary.clone();
            let final_path = path.clone();
            let downloaded = tokio::task::spawn_blocking(move || -> Result<(), String> {
                let client =
                    HttpsFetcher::for_url(&url, MAX_FIRMWARE_BYTES, Duration::from_secs(60))?;
                let mut file = std::fs::File::create(&download_path)
                    .map_err(|error| format!("Failed to store OTA image: {error}"))?;
                client
                    .download_absolute(&url, &mut file)
                    .map_err(|error| format!("Failed to download OTA image: {error:?}"))?;
                file.sync_all()
                    .map_err(|error| format!("Failed to store OTA image: {error}"))?;
                std::fs::rename(&download_path, &final_path)
                    .map_err(|error| format!("Failed to store OTA image: {error}"))?;
                Ok(())
            })
            .await
            .map_err(|error| error.to_string())?;
            if let Err(error) = downloaded {
                let _ = std::fs::remove_file(&temporary);
                return Err(error);
            }
            let sha = sha512.map(str::to_owned);
            let parse_path = path.clone();
            let parsed = tokio::task::spawn_blocking(move || {
                let firmware = OtaFirmware::from_file(&parse_path, sha.as_deref())?;
                parse_ota_firmware(firmware)
            })
            .await
            .map_err(|error| error.to_string())?;
            match parsed {
                Ok(image) => {
                    self.prune_firmware_files();
                    Ok(image)
                }
                Err(error) => {
                    let _ = std::fs::remove_file(&path);
                    Err(error)
                }
            }
        } else {
            let path = self.local_path(url)?;
            let sha = sha512.map(str::to_owned);
            tokio::task::spawn_blocking(move || {
                let firmware = OtaFirmware::from_file(&path, sha.as_deref())?;
                parse_ota_firmware(firmware)
            })
            .await
            .map_err(|error| error.to_string())?
        }
    }

    fn prune_firmware_files(&self) {
        let directory = self.ota_dir();
        let Ok(entries) = std::fs::read_dir(&directory) else {
            return;
        };
        // Never delete a file referenced by a scheduled update.
        let scheduled: HashSet<String> = self
            .context
            .zigbee
            .devices_iterator(utils::device_not_coordinator)
            .into_iter()
            .filter_map(|device| device.zh.scheduled_ota())
            .filter_map(|source| source.url)
            .collect();
        let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                if scheduled.contains(&path.display().to_string()) {
                    return None;
                }
                let metadata = entry.metadata().ok()?;
                if !metadata.is_file() {
                    return None;
                }
                let name = path.file_name()?.to_str()?.to_owned();
                if !(name.ends_with(".ota") || name.ends_with(".bin")) {
                    return None;
                }
                Some((metadata.modified().ok()?, path))
            })
            .collect();
        if files.len() <= MAX_FIRMWARE_FILES {
            return;
        }
        files.sort_by_key(|(modified, _)| *modified);
        let remove = files.len() - MAX_FIRMWARE_FILES;
        for (_, path) in files.into_iter().take(remove) {
            let _ = std::fs::remove_file(path);
        }
    }

    fn write_firmware_hex(
        &self,
        hex: &str,
        file_name: Option<&str>,
        ieee: &str,
    ) -> Result<String, String> {
        let bytes = decode_hex(hex)?;
        if bytes.len() as u64 > MAX_FIRMWARE_BYTES {
            return Err("Firmware file is too large".to_owned());
        }
        let name = match file_name {
            Some(name) => {
                validate_firmware_file_name(name)?;
                name.to_owned()
            }
            None => format!(
                "{}_{}.ota",
                ieee,
                zigbee_apiarist::utils::datetime::now_ms()
            ),
        };
        let directory = self.ota_dir();
        std::fs::create_dir_all(&directory)
            .map_err(|error| format!("Failed to create OTA directory: {error}"))?;
        let free = free_space(&directory).unwrap_or(u64::MAX);
        let needed = bytes.len() as u64 + FREE_SPACE_HEADROOM;
        if free < needed {
            return Err(format!(
                "Not enough free space for OTA image (need {needed} bytes, have {free})"
            ));
        }
        let path = directory.join(name);
        let temporary = path.with_extension("tmp");
        if let Err(error) = std::fs::write(&temporary, &bytes) {
            let _ = std::fs::remove_file(&temporary);
            return Err(format!("Failed to store OTA image: {error}"));
        }
        if let Err(error) = std::fs::rename(&temporary, &path) {
            let _ = std::fs::remove_file(&temporary);
            return Err(format!("Failed to store OTA image: {error}"));
        }
        self.prune_firmware_files();
        Ok(path.display().to_string())
    }

    fn data_settings(&self, payload: Option<&Value>) -> OtaDataSettings {
        let mut settings = OtaDataSettings::from_settings(&self.settings_ota());
        let Some(payload) = payload else {
            return settings;
        };
        if let Some(value) = payload
            .get("image_block_request_timeout")
            .and_then(Value::as_u64)
        {
            if value > 0 {
                settings.request_timeout = value;
            }
        }
        if let Some(value) = payload
            .get("image_block_response_delay")
            .and_then(Value::as_u64)
        {
            settings.response_delay = value;
        }
        if let Some(value) = payload
            .get("default_maximum_data_size")
            .and_then(Value::as_u64)
        {
            if value > 0 {
                settings.base_size = value;
            }
        }
        settings
    }

    async fn run_update(
        self: &Arc<Self>,
        device: Arc<Device>,
        source: OtaSource,
        request: Option<(Value, u8)>,
        endpoint: Option<Arc<Endpoint>>,
        data_settings: OtaDataSettings,
        progress_state: bool,
    ) -> Result<(OtaCurrentImage, Option<OtaCurrentImage>), String> {
        let zh = device.zh.clone();
        let endpoint = endpoint.or_else(|| zh.ota_endpoint()).ok_or_else(|| {
            format!(
                "No endpoint found with OTA cluster support for {}",
                zh.ieee_addr()
            )
        })?;
        let (payload, tsn) = match request {
            Some(request) => request,
            None => zh.notify_ota(&endpoint).await?,
        };
        let current = OtaCurrentImage::from_payload(&payload)?;
        let extra = OtaExtraMetas::from_json(&device.ota_extra_metas());

        let mut image: Option<OtaImage> = None;
        match &source.url {
            Some(url) if !url.ends_with(".json") => {
                let parsed = self.load_firmware(url, None).await?;
                let available = if source.downgrade {
                    parsed.header.file_version < current.file_version
                } else {
                    parsed.header.file_version > current.file_version
                };
                if available {
                    image = Some(parsed);
                }
            }
            _ => {
                let images = self.load_index(&source).await?;
                let check = zh
                    .check_ota(
                        &images,
                        Some(payload.clone()),
                        &extra,
                        source.downgrade,
                        Some(endpoint.clone()),
                    )
                    .await?;
                if check.available {
                    if let Some(meta) = check.available_meta {
                        image = Some(
                            self.load_firmware(&meta.url, meta.sha512.as_deref())
                                .await?,
                        );
                    }
                }
            }
        }

        let abort = Arc::new(AtomicBool::new(false));
        self.abort_flags
            .lock()
            .unwrap()
            .insert(zh.ieee_addr(), abort.clone());

        if progress_state {
            self.publish_update(&device, "updating", None, Some(0), None)
                .await;
        }

        let this = self.clone();
        let device_for_progress = device.clone();
        let on_progress: Arc<dyn Fn(u32, u64) + Send + Sync> =
            Arc::new(move |progress, remaining| {
                let this = this.clone();
                let device = device_for_progress.clone();
                tokio::spawn(async move {
                    this.publish_update(&device, "updating", None, Some(progress), Some(remaining))
                        .await;
                });
            });

        let result = zh
            .update_ota(
                image,
                &payload,
                tsn,
                data_settings,
                abort,
                on_progress,
                Some(endpoint),
            )
            .await;
        self.abort_flags.lock().unwrap().remove(&zh.ieee_addr());
        result
    }

    async fn read_firmware_info(device: &Arc<Device>) -> Option<Value> {
        let endpoint = device
            .zh
            .endpoints()
            .into_iter()
            .find(|endpoint| endpoint.supports_input_cluster(Value::from("genBasic")))?;
        let result = endpoint
            .read(
                Value::from("genBasic"),
                json!(["dateCode", "swBuildId"]),
                Some(Options {
                    send_policy: Some(SendPolicy::Immediate),
                    ..Default::default()
                }),
            )
            .await
            .ok()?;
        Some(json!({
            "software_build_id": result.get("swBuildId").cloned().unwrap_or(Value::Null),
            "date_code": result.get("dateCode").cloned().unwrap_or(Value::Null),
        }))
    }

    fn register_announce_waiter(&self, ieee: &str) -> Arc<tokio::sync::Notify> {
        self.announce_waiters.register(ieee)
    }

    fn remove_announce_waiter(&self, ieee: &str) {
        self.announce_waiters.remove(ieee);
    }

    async fn wait_for_announce(
        &self,
        ieee: &str,
        notify: Arc<tokio::sync::Notify>,
    ) -> Result<(), String> {
        self.announce_waiters
            .wait(ieee, notify, ANNOUNCE_TIMEOUT)
            .await
    }

    async fn on_device_message(self: &Arc<Self>, data: Value) {
        if !self.enabled() || self.stop.load(Ordering::SeqCst) {
            return;
        }
        if data.get("type").and_then(Value::as_str) != Some("commandQueryNextImageRequest") {
            return;
        }
        let Some(ieee) = data
            .get("device")
            .and_then(|device| device.get("ieeeAddr"))
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            return;
        };
        let Some(device) = self.context.zigbee.resolve_device(&ieee) else {
            return;
        };
        device.resolve_definition(false);
        if device.definition().is_none() || self.in_progress.lock().unwrap().contains(&ieee) {
            return;
        }

        let Some(tsn) = data
            .get("meta")
            .and_then(|meta| meta.get("zclTransactionSequenceNumber"))
            .and_then(Value::as_u64)
            .map(|value| value as u8)
        else {
            self.context.logger.lock().unwrap().error(
                &format!(
                    "Missing 'queryNextImageRequest' transaction sequence number for '{ieee}' (cannot match reply)"
                ),
                NS,
            );
            return;
        };
        let payload = data.get("data").cloned().unwrap_or_else(|| json!({}));
        let endpoint = data
            .get("endpoint")
            .and_then(|endpoint| endpoint.get("ID"))
            .and_then(Value::as_u64)
            .and_then(|id| device.zh.get_endpoint(id as u8));

        let scheduled = device.zh.scheduled_ota();
        if let Some(source) = scheduled {
            if source.url.is_some() || Self::ota_supported(&device) {
                self.in_progress.lock().unwrap().insert(ieee.clone());
                self.context.logger.lock().unwrap().info(
                    &format!("Updating '{}' to latest firmware", device.name()),
                    NS,
                );
                let update_slot = match self.try_acquire_update_slot() {
                    Ok(slot) => slot,
                    Err(_) => {
                        self.in_progress.lock().unwrap().remove(&ieee);
                        return;
                    }
                };
                let announce = self.register_announce_waiter(&ieee);
                let result = self
                    .run_update(
                        device.clone(),
                        source,
                        Some((payload, tsn)),
                        endpoint.clone(),
                        self.data_settings(None),
                        true,
                    )
                    .await;
                drop(update_slot);
                match result {
                    Ok((from, Some(to))) => match self.wait_for_announce(&ieee, announce).await {
                        Ok(()) => {
                            self.after_successful_update(&device, &to).await;
                            self.context.logger.lock().unwrap().info(
                                &format!(
                                    "Device '{}' was OTA updated from '{}' to '{}'",
                                    device.name(),
                                    from.file_version,
                                    to.file_version
                                ),
                                NS,
                            );
                        }
                        Err(error) => {
                            self.clear_progress_and_remaining(&device);
                            self.publish_update(&device, "idle", None, None, None).await;
                            self.context.logger.lock().unwrap().error(
                                    &format!(
                                        "OTA transfer of '{}' finished but could not be confirmed: {error}",
                                        device.name()
                                    ),
                                    NS,
                                );
                        }
                    },
                    Ok((_, None)) => {
                        self.remove_announce_waiter(&ieee);
                        device.zh.unschedule_ota();
                        self.publish_update(&device, "idle", None, None, None).await;
                        self.context.logger.lock().unwrap().info(
                            &format!(
                                "No OTA image currently available for '{}'. Unscheduled.",
                                device.name()
                            ),
                            NS,
                        );
                    }
                    Err(error) => {
                        self.remove_announce_waiter(&ieee);
                        device.zh.unschedule_ota();
                        self.context.logger.lock().unwrap().error(
                            &format!(
                                "OTA update of '{}' failed ({error}). Unscheduled; re-schedule explicitly after checking the device state.",
                                device.name()
                            ),
                            NS,
                        );
                        self.clear_progress_and_remaining(&device);
                        self.publish_update(&device, "idle", None, None, None).await;
                    }
                }
                self.in_progress.lock().unwrap().remove(&ieee);
                return;
            }
        }

        let ota_supported = Self::ota_supported(&device);
        if ota_supported {
            let options = device.options();
            let automatic_enabled = self.settings_ota()["enable_automatic_update_check"]
                .as_bool()
                .unwrap_or(false);
            let disable = !automatic_enabled
                || options
                    .get("disable_automatic_update_check")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                || self.settings_ota()["disable_automatic_update_check"]
                    .as_bool()
                    .unwrap_or(false);
            if !disable {
                let interval = self.settings_ota()["update_check_interval"]
                    .as_u64()
                    .unwrap_or(1440);
                let now = zigbee_apiarist::utils::datetime::now_ms();
                let check = automatic_check_due(
                    self.last_checked.lock().unwrap().get(&ieee).copied(),
                    now,
                    interval,
                );
                if check {
                    self.in_progress.lock().unwrap().insert(ieee.clone());
                    self.last_checked.lock().unwrap().insert(ieee.clone(), now);
                    let extra = OtaExtraMetas::from_json(&device.ota_extra_metas());
                    let result = async {
                        let images = self
                            .load_index(&OtaSource {
                                url: None,
                                downgrade: false,
                            })
                            .await?;
                        device
                            .zh
                            .check_ota(
                                &images,
                                Some(payload.clone()),
                                &extra,
                                false,
                                endpoint.clone(),
                            )
                            .await
                    }
                    .await;
                    match result {
                        Ok(check) => {
                            self.publish_update(&device, "", Some(&check), None, None)
                                .await;
                            if check.available {
                                self.context.logger.lock().unwrap().info(
                                    &format!("OTA update available for '{}'", device.name()),
                                    NS,
                                );
                            }
                        }
                        Err(error) => {
                            self.context.logger.lock().unwrap().debug(
                                &format!(
                                    "Failed to check if OTA update available for '{}' ({error})",
                                    device.name()
                                ),
                                NS,
                            );
                            self.publish_update(&device, "idle", None, None, None).await;
                        }
                    }
                }
            }
        }

        // Stop the client from requesting OTAs even when no image is offered.
        if let Some(endpoint) = endpoint {
            let _ = endpoint
                .command_response(
                    Value::from("genOta"),
                    Value::from("queryNextImageResponse"),
                    json!({"status": ota::STATUS_NO_IMAGE_AVAILABLE}),
                    None,
                    Some(tsn),
                )
                .await;
        }
        self.in_progress.lock().unwrap().remove(&ieee);
    }

    async fn on_mqtt_message(self: &Arc<Self>, data: Value) {
        let topic = data.get("topic").and_then(Value::as_str).unwrap_or("");
        let Some(captures) = self.request_regex.captures(topic) else {
            return;
        };
        let Some(action) = captures.get(1).map(|value| value.as_str().to_string()) else {
            return;
        };
        let suffix = captures.get(2).map(|value| value.as_str().to_string());
        let text = data.get("message").and_then(Value::as_str).unwrap_or("");
        let message = utils::parse_json(text, text);
        let message_object = message.is_object();
        if message_object && message.get("id").is_none() {
            self.publish_error(
                &format!("bridge/response/device/ota_update/{action}"),
                &message,
                "Invalid payload",
            )
            .await;
            return;
        }
        if !self.enabled() {
            self.publish_error(
                &format!("bridge/response/device/ota_update/{action}"),
                &message,
                "OTA updates are disabled (advanced.enable_ota=false)",
            )
            .await;
            return;
        }

        let id = if message_object {
            message
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        } else {
            message.as_str().unwrap_or_default().to_string()
        };
        let Some(device) = self.resolve_device(&id) else {
            self.publish_error(
                &format!("bridge/response/device/ota_update/{action}"),
                &message,
                &format!("Device '{id}' does not exist"),
            )
            .await;
            return;
        };
        if Self::is_coordinator(&device) {
            self.publish_error(
                &format!("bridge/response/device/ota_update/{action}"),
                &message,
                "OTA updates are not supported for the coordinator",
            )
            .await;
            return;
        }
        let ieee = device.ieee_addr();
        let downgrade = suffix.as_deref() == Some("downgrade");
        let abort = suffix.as_deref() == Some("abort");

        if self.in_progress.lock().unwrap().contains(&ieee) {
            if abort {
                device.zh.abort_ota();
                self.in_progress.lock().unwrap().remove(&ieee);
                self.clear_progress_and_remaining(&device);
                self.publish_update(&device, "available", None, None, None)
                    .await;
                self.publish_response(
                    "bridge/response/device/ota_update/update/abort",
                    &message,
                    json!({"id": id}),
                )
                .await;
            } else {
                self.publish_error(
                    &format!("bridge/response/device/ota_update/{action}"),
                    &message,
                    &format!(
                        "OTA update or check for update already in progress for '{}'",
                        device.name()
                    ),
                )
                .await;
            }
            return;
        }

        match action.as_str() {
            "check" => {
                if message_object {
                    if message.get("url").is_none() && !Self::ota_supported(&device) {
                        self.publish_error(
                            "bridge/response/device/ota_update/check",
                            &message,
                            &format!("Device '{}' does not support OTA updates", device.name()),
                        )
                        .await;
                        return;
                    }
                } else if !Self::ota_supported(&device) {
                    self.publish_error(
                        "bridge/response/device/ota_update/check",
                        &message,
                        &format!("Device '{}' does not support OTA updates", device.name()),
                    )
                    .await;
                    return;
                }
                self.in_progress.lock().unwrap().insert(ieee.clone());
                self.context.logger.lock().unwrap().info(
                    &format!("Checking if OTA update available for '{}'", device.name()),
                    NS,
                );
                let source = OtaSource {
                    url: message
                        .get("url")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    downgrade,
                };
                let extra = OtaExtraMetas::from_json(&device.ota_extra_metas());
                let result = async {
                    let images = self.load_index(&source).await?;
                    device
                        .zh
                        .check_ota(&images, None, &extra, downgrade, None)
                        .await
                }
                .await;
                match result {
                    Ok(check) => {
                        self.context.logger.lock().unwrap().info(
                            &format!(
                                "{}OTA update available for '{}'",
                                if check.available { "" } else { "No " },
                                device.name()
                            ),
                            NS,
                        );
                        self.publish_update(&device, "", Some(&check), None, None)
                            .await;
                        self.last_checked
                            .lock()
                            .unwrap()
                            .insert(ieee.clone(), zigbee_apiarist::utils::datetime::now_ms());
                        self.publish_response(
                            "bridge/response/device/ota_update/check",
                            &message,
                            check_response_data(
                                &id,
                                check.available,
                                downgrade,
                                check.available_meta.as_ref(),
                            ),
                        )
                        .await;
                    }
                    Err(error) => {
                        self.publish_error(
                            "bridge/response/device/ota_update/check",
                            &message,
                            &format!(
                                "Failed to check if OTA update available for '{}' ({error})",
                                device.name()
                            ),
                        )
                        .await;
                    }
                }
                self.in_progress.lock().unwrap().remove(&ieee);
            }
            "update" => {
                if abort {
                    self.publish_error(
                        "bridge/response/device/ota_update/update",
                        &message,
                        &format!("No OTA in progress to abort for device '{}'", device.name()),
                    )
                    .await;
                    return;
                }
                let source = if let Some(hex) = message.get("hex") {
                    let Some(hex_data) = hex.get("data").and_then(Value::as_str) else {
                        self.publish_error(
                            "bridge/response/device/ota_update/update",
                            &message,
                            "Invalid payload",
                        )
                        .await;
                        return;
                    };
                    match self.write_firmware_hex(
                        hex_data,
                        hex.get("file_name").and_then(Value::as_str),
                        &ieee,
                    ) {
                        Ok(path) => OtaSource {
                            url: Some(path),
                            downgrade,
                        },
                        Err(error) => {
                            self.publish_error(
                                "bridge/response/device/ota_update/update",
                                &message,
                                &error,
                            )
                            .await;
                            return;
                        }
                    }
                } else if let Some(url) = message.get("url").and_then(Value::as_str) {
                    OtaSource {
                        url: Some(url.to_owned()),
                        downgrade,
                    }
                } else if Self::ota_supported(&device) {
                    OtaSource {
                        url: None,
                        downgrade,
                    }
                } else {
                    self.publish_error(
                        "bridge/response/device/ota_update/update",
                        &message,
                        &format!("Device '{}' does not support OTA updates", device.name()),
                    )
                    .await;
                    return;
                };

                self.in_progress.lock().unwrap().insert(ieee.clone());
                self.context.logger.lock().unwrap().info(
                    &format!(
                        "OTA updating '{}' to {} firmware",
                        device.name(),
                        if downgrade { "previous" } else { "latest" }
                    ),
                    NS,
                );
                let firmware_from = Self::read_firmware_info(&device).await;
                let update_slot = match self.try_acquire_update_slot() {
                    Ok(slot) => slot,
                    Err(error) => {
                        self.publish_error(
                            "bridge/response/device/ota_update/update",
                            &message,
                            &error,
                        )
                        .await;
                        self.in_progress.lock().unwrap().remove(&ieee);
                        return;
                    }
                };
                let announce = self.register_announce_waiter(&ieee);
                let result = self
                    .run_update(
                        device.clone(),
                        source,
                        None,
                        None,
                        self.data_settings(if message_object { Some(&message) } else { None }),
                        true,
                    )
                    .await;
                drop(update_slot);
                match result {
                    Ok((from, Some(to))) => {
                        if let Err(error) = self.wait_for_announce(&ieee, announce).await {
                            self.clear_progress_and_remaining(&device);
                            self.publish_update(&device, "idle", None, None, None).await;
                            self.publish_error(
                                "bridge/response/device/ota_update/update",
                                &message,
                                &format!(
                                    "OTA transfer of '{}' finished but device did not announce; firmware state is unverified ({error})",
                                    device.name()
                                ),
                            )
                            .await;
                            self.in_progress.lock().unwrap().remove(&ieee);
                            return;
                        }
                        self.after_successful_update(&device, &to).await;
                        let firmware_to = Self::read_firmware_info(&device).await;
                        self.context.logger.lock().unwrap().info(
                            &format!(
                                "Device '{}' was OTA updated from '{}' to '{}'",
                                device.name(),
                                from.file_version,
                                to.file_version
                            ),
                            NS,
                        );

                        self.publish_response(
                            "bridge/response/device/ota_update/update",
                            &message,
                            update_response_data(
                                &id,
                                &from,
                                &to,
                                firmware_from.as_ref(),
                                firmware_to.as_ref(),
                            ),
                        )
                        .await;
                    }
                    Ok((from, None)) => {
                        self.remove_announce_waiter(&ieee);
                        self.clear_progress_and_remaining(&device);
                        self.publish_update(
                            &device,
                            "",
                            Some(&zigbee_apiarist::controller::helpers::ota::OtaCheckResult {
                                available: false,
                                current: from,
                                available_meta: None,
                            }),
                            None,
                            None,
                        )
                        .await;
                        self.publish_error(
                            "bridge/response/device/ota_update/update",
                            &message,
                            &format!(
                                "Update of '{}' failed (No image currently available)",
                                device.name()
                            ),
                        )
                        .await;
                    }
                    Err(error) => {
                        self.remove_announce_waiter(&ieee);
                        self.clear_progress_and_remaining(&device);
                        self.publish_update(&device, "available", None, None, None)
                            .await;
                        self.publish_error(
                            "bridge/response/device/ota_update/update",
                            &message,
                            &format!("OTA update of '{}' failed ({error})", device.name()),
                        )
                        .await;
                    }
                }
                self.in_progress.lock().unwrap().remove(&ieee);
            }
            "schedule" => {
                let source = if let Some(hex) = message.get("hex") {
                    let Some(hex_data) = hex.get("data").and_then(Value::as_str) else {
                        self.publish_error(
                            "bridge/response/device/ota_update/schedule",
                            &message,
                            "Invalid payload",
                        )
                        .await;
                        return;
                    };
                    match self.write_firmware_hex(
                        hex_data,
                        hex.get("file_name").and_then(Value::as_str),
                        &ieee,
                    ) {
                        Ok(path) => OtaSource {
                            url: Some(path),
                            downgrade,
                        },
                        Err(error) => {
                            self.publish_error(
                                "bridge/response/device/ota_update/schedule",
                                &message,
                                &error,
                            )
                            .await;
                            return;
                        }
                    }
                } else if let Some(url) = message.get("url").and_then(Value::as_str) {
                    OtaSource {
                        url: Some(url.to_owned()),
                        downgrade,
                    }
                } else if Self::ota_supported(&device) {
                    OtaSource {
                        url: None,
                        downgrade,
                    }
                } else {
                    self.publish_error(
                        "bridge/response/device/ota_update/schedule",
                        &message,
                        &format!("Device '{}' does not support OTA updates", device.name()),
                    )
                    .await;
                    return;
                };
                if let Err(error) = device.zh.schedule_ota(source.clone()) {
                    self.publish_error(
                        "bridge/response/device/ota_update/schedule",
                        &message,
                        &error,
                    )
                    .await;
                    return;
                }
                self.publish_update(&device, "scheduled", None, None, None)
                    .await;
                self.publish_response(
                    "bridge/response/device/ota_update/schedule",
                    &message,
                    schedule_response_data(&id, source.url.as_deref()),
                )
                .await;
            }
            "unschedule" => {
                if let Some(source) = device.zh.scheduled_ota() {
                    if let Some(url) = source.url {
                        if url.starts_with(&self.ota_dir().display().to_string()) {
                            let _ = std::fs::remove_file(&url);
                        }
                    }
                }
                device.zh.unschedule_ota();
                self.publish_update(&device, "idle", None, None, None).await;
                self.publish_response(
                    "bridge/response/device/ota_update/unschedule",
                    &message,
                    json!({"id": id}),
                )
                .await;
            }
            _ => {}
        }
    }
}

impl Extension for OtaUpdate {
    fn name(&self) -> &'static str {
        "OTAUpdate"
    }

    fn context(&self) -> &ExtensionContext {
        &self.context
    }

    fn start(self: Arc<Self>) -> ExtensionFuture {
        Box::pin(async move {
            let bus = self.context.event_bus.clone();
            let this = self.clone();
            bus.lock().unwrap().on_mqtt_message(
                self.context.key,
                Arc::new(move |data| {
                    let this = this.clone();
                    tokio::spawn(async move { this.on_mqtt_message(data).await });
                }),
            );

            if !self.enabled() {
                self.context
                    .logger
                    .lock()
                    .unwrap()
                    .info("OTA updates are disabled (advanced.enable_ota=false)", NS);
            }

            // Listeners stay attached while the gate is off so enabling
            // `advanced.enable_ota` at runtime takes effect without a restart.
            let bus = self.context.event_bus.clone();
            let this = self.clone();
            bus.lock().unwrap().on_device_message(
                self.context.key,
                Arc::new(move |data| {
                    let this = this.clone();
                    tokio::spawn(async move { this.on_device_message(data).await });
                }),
            );

            let bus = self.context.event_bus.clone();
            let this = self.clone();
            bus.lock().unwrap().on_device_announce(
                self.context.key,
                Arc::new(move |data| {
                    if let Some(ieee) = data
                        .get("device")
                        .and_then(|device| device.get("ieeeAddr"))
                        .and_then(Value::as_str)
                    {
                        this.announce_waiters.signal(ieee);
                    }
                }),
            );

            // A restart during an update must not leave a stale `updating`
            // state or a progress bar; upstream does the same at start.
            for device in self
                .context
                .zigbee
                .devices_iterator(utils::device_not_coordinator)
            {
                let id = device.entity_id();
                self.context
                    .state
                    .lock()
                    .unwrap()
                    .mutate_cached(&id, |value| {
                        let Some(update) = value.get_mut("update").and_then(Value::as_object_mut)
                        else {
                            return;
                        };
                        update.remove("progress");
                        update.remove("remaining");
                        if update.get("state").and_then(Value::as_str) == Some("updating") {
                            update.insert("state".to_owned(), json!("idle"));
                        }
                    });
            }

            Ok(())
        })
    }

    fn stop(self: Arc<Self>) -> ExtensionFuture {
        Box::pin(async move {
            self.stop.store(true, Ordering::SeqCst);
            for abort in self.abort_flags.lock().unwrap().values() {
                abort.store(true, Ordering::SeqCst);
            }
            self.context
                .event_bus
                .lock()
                .unwrap()
                .remove_listeners(self.context.key);
            Ok(())
        })
    }
}

/// Upstream clears stale OTA progress and a `updating` state at start
/// (`otaUpdate.ts:60-73`). Extracted so the restart cleanup is testable.
fn automatic_check_due(last_checked: Option<u64>, now: u64, interval_minutes: u64) -> bool {
    last_checked
        .is_none_or(|last| now.saturating_sub(last) > interval_minutes.saturating_mul(60_000))
}

fn clear_stale_ota_update(value: &mut Value) {
    let Some(update) = value.get_mut("update").and_then(Value::as_object_mut) else {
        return;
    };
    update.remove("progress");
    update.remove("remaining");
    if update.get("state").and_then(Value::as_str) == Some("updating") {
        update.insert("state".to_owned(), json!("idle"));
    }
}

fn check_response_data(
    id: &str,
    available: bool,
    downgrade: bool,
    meta: Option<&OtaImageMeta>,
) -> Value {
    let mut data = serde_json::Map::new();
    data.insert("id".to_owned(), json!(id));
    data.insert("update_available".to_owned(), json!(available));
    data.insert("downgrade".to_owned(), json!(downgrade));
    if let Some(meta) = meta {
        data.insert("source".to_owned(), json!(meta.url));
        if let Some(notes) = &meta.release_notes {
            data.insert("release_notes".to_owned(), json!(notes));
        }
    }
    Value::Object(data)
}

fn update_side(version: u32, info: Option<&Value>) -> Value {
    let mut side = serde_json::Map::new();
    side.insert("file_version".to_owned(), json!(version));
    for key in ["software_build_id", "date_code"] {
        if let Some(value) = info
            .and_then(|info| info.get(key))
            .filter(|value| !value.is_null())
        {
            side.insert(key.to_owned(), value.clone());
        }
    }
    Value::Object(side)
}

fn update_response_data(
    id: &str,
    from: &OtaCurrentImage,
    to: &OtaCurrentImage,
    firmware_from: Option<&Value>,
    firmware_to: Option<&Value>,
) -> Value {
    let mut data = serde_json::Map::new();
    data.insert("id".to_owned(), json!(id));
    data.insert(
        "from".to_owned(),
        update_side(from.file_version, firmware_from),
    );
    data.insert("to".to_owned(), update_side(to.file_version, firmware_to));
    Value::Object(data)
}

fn schedule_response_data(id: &str, url: Option<&str>) -> Value {
    let mut data = serde_json::Map::new();
    data.insert("id".to_owned(), json!(id));
    if let Some(url) = url {
        data.insert("url".to_owned(), json!(url));
    }
    Value::Object(data)
}

/// Upstream `#getEntityPublishPayload` (`otaUpdate.ts:222-256`).
fn build_update_payload(
    existing_update: &Value,
    state: &str,
    check: Option<&zigbee_apiarist::controller::helpers::ota::OtaCheckResult>,
    progress: Option<u32>,
    remaining: Option<u64>,
) -> Value {
    let mut update = serde_json::Map::new();
    update.insert("state".to_owned(), json!(state));
    match check {
        Some(check) => {
            update.insert(
                "state".to_owned(),
                json!(if check.available { "available" } else { "idle" }),
            );
            update.insert(
                "installed_version".to_owned(),
                json!(check.current.file_version),
            );
            update.insert(
                "latest_version".to_owned(),
                json!(check
                    .available_meta
                    .as_ref()
                    .map(|meta| meta.file_version)
                    .unwrap_or(check.current.file_version)),
            );
            update.insert(
                "latest_source".to_owned(),
                check
                    .available_meta
                    .as_ref()
                    .map(|meta| json!(meta.url))
                    .unwrap_or(Value::Null),
            );
            update.insert(
                "latest_release_notes".to_owned(),
                check
                    .available_meta
                    .as_ref()
                    .and_then(|meta| meta.release_notes.clone())
                    .map(Value::String)
                    .unwrap_or(Value::Null),
            );
        }
        None => {
            for (key, value) in existing_update.as_object().cloned().unwrap_or_default() {
                if !matches!(key.as_str(), "state" | "progress" | "remaining") {
                    update.insert(key, value);
                }
            }
        }
    }
    if let Some(progress) = progress {
        update.insert("progress".to_owned(), json!(progress));
    }
    if let Some(remaining) = remaining {
        update.insert("remaining".to_owned(), json!(remaining));
    }
    Value::Object(update)
}

fn decode_hex(text: &str) -> Result<Vec<u8>, String> {
    let text = text.trim();
    if text.len() % 2 != 0 {
        return Err("Invalid hex firmware (odd number of digits)".to_owned());
    }
    let mut bytes = Vec::with_capacity(text.len() / 2);
    let mut chars = text.as_bytes().chunks_exact(2);
    for pair in &mut chars {
        let high = (pair[0] as char)
            .to_digit(16)
            .ok_or_else(|| "Invalid hex firmware".to_owned())?;
        let low = (pair[1] as char)
            .to_digit(16)
            .ok_or_else(|| "Invalid hex firmware".to_owned())?;
        bytes.push(((high << 4) | low) as u8);
    }
    Ok(bytes)
}

fn validate_firmware_file_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.chars().any(char::is_control)
    {
        return Err("Invalid firmware file name".to_owned());
    }
    Ok(())
}

#[cfg(unix)]
fn free_space(path: &Path) -> Option<u64> {
    use std::ffi::CString;
    let path = CString::new(path.as_os_str().as_encoded_bytes()).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut stat) } != 0 {
        return None;
    }
    let block_size = if stat.f_frsize > 0 {
        stat.f_frsize
    } else {
        stat.f_bsize
    };
    Some(stat.f_bavail as u64 * block_size as u64)
}

#[cfg(not(unix))]
fn free_space(_path: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_decoder_rejects_invalid_input() {
        assert_eq!(decode_hex("0aFF").unwrap(), vec![0x0a, 0xff]);
        assert!(decode_hex("abc").is_err());
        assert!(decode_hex("zz").is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn announce_before_wait_is_not_lost() {
        let waiters = AnnounceWaiters::default();
        let notify = waiters.register("0x01");
        waiters.signal("0x01");
        assert!(waiters
            .wait("0x01", notify, Duration::from_secs(1))
            .await
            .is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn announce_timeout_is_an_error_and_cleans_the_waiter() {
        let waiters = AnnounceWaiters::default();
        let notify = waiters.register("0x02");
        let error = waiters
            .wait("0x02", notify, Duration::from_millis(10))
            .await
            .unwrap_err();
        assert!(error.contains("did not announce"));
        assert!(waiters.waiters.lock().unwrap().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn announce_during_wait_resolves_immediately() {
        let waiters = Arc::new(AnnounceWaiters::default());
        let notify = waiters.register("0x03");
        let signal = waiters.clone();
        tokio::spawn(async move {
            tokio::task::yield_now().await;
            signal.signal("0x03");
        });
        assert!(waiters
            .wait("0x03", notify, Duration::from_secs(1))
            .await
            .is_ok());
    }

    #[test]
    fn update_payload_maps_check_and_progress() {
        use zigbee_apiarist::controller::helpers::ota::{
            OtaCheckResult, OtaCurrentImage, OtaImageMeta,
        };
        let check = OtaCheckResult {
            available: true,
            current: OtaCurrentImage {
                manufacturer_code: 1,
                image_type: 2,
                file_version: 10,
                hardware_version: None,
            },
            available_meta: Some(OtaImageMeta {
                manufacturer_code: 1,
                image_type: 2,
                file_version: 12,
                url: "https://example.invalid/fw.ota".to_owned(),
                sha512: None,
                model_id: None,
                manufacturer_name: Vec::new(),
                min_file_version: None,
                max_file_version: None,
                hardware_version_min: None,
                hardware_version_max: None,
                ota_header_string: None,
                force: false,
                release_notes: Some("notes".to_owned()),
            }),
        };
        let payload = build_update_payload(&json!({}), "", Some(&check), None, None);
        assert_eq!(payload["state"], "available");
        assert_eq!(payload["installed_version"], 10);
        assert_eq!(payload["latest_version"], 12);
        assert_eq!(payload["latest_source"], "https://example.invalid/fw.ota");
        assert_eq!(payload["latest_release_notes"], "notes");

        let existing = json!({
            "state": "available",
            "installed_version": 10,
            "latest_version": 12,
            "latest_source": "https://example.invalid/fw.ota",
            "latest_release_notes": "notes",
            "progress": 20,
            "remaining": 7,
        });
        let updating = build_update_payload(&existing, "updating", None, Some(55), Some(3));
        assert_eq!(updating["state"], "updating");
        assert_eq!(updating["installed_version"], 10);
        assert_eq!(updating["progress"], 55);
        assert_eq!(updating["remaining"], 3);

        let idle = build_update_payload(
            &existing,
            "idle",
            Some(&OtaCheckResult {
                available: false,
                current: check.current.clone(),
                available_meta: None,
            }),
            None,
            None,
        );
        assert_eq!(idle["state"], "idle");
        assert_eq!(idle["latest_version"], 10);
        assert!(idle.get("progress").is_none());
    }

    #[test]
    fn automatic_check_interval_boundaries() {
        let interval = 1440;
        let minute = 60_000;
        assert!(automatic_check_due(None, 10 * minute, interval));
        assert!(!automatic_check_due(Some(0), interval * minute, interval));
        assert!(automatic_check_due(
            Some(0),
            interval * minute + 1,
            interval
        ));
        assert!(!automatic_check_due(Some(10), 9, interval));
    }

    #[test]
    fn restart_cleanup_clears_updating_and_progress() {
        let mut updating = json!({
            "temperature": 21,
            "update": {
                "state": "updating",
                "progress": 42,
                "remaining": 7,
                "installed_version": 10,
                "latest_version": 12,
            },
        });
        clear_stale_ota_update(&mut updating);
        assert_eq!(updating["update"]["state"], "idle");
        assert!(updating["update"].get("progress").is_none());
        assert!(updating["update"].get("remaining").is_none());
        assert_eq!(updating["update"]["installed_version"], 10);
        assert_eq!(updating["temperature"], 21);

        let mut idle = json!({"update": {"state": "idle", "progress": 1}});
        clear_stale_ota_update(&mut idle);
        assert_eq!(idle["update"]["state"], "idle");
        assert!(idle["update"].get("progress").is_none());
    }

    #[test]
    fn mqtt_and_state_payloads_match_pinned_node_oracle() {
        use serde_json::json;
        use zigbee_apiarist::controller::helpers::ota::{
            OtaCheckResult, OtaCurrentImage, OtaImageMeta,
        };

        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/ota_payloads.json");
        let fixture: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let cases = &fixture["cases"];
        let meta = |version: u32, url: &str, notes: Option<&str>| OtaImageMeta {
            manufacturer_code: 1,
            image_type: 2,
            file_version: version,
            url: url.to_owned(),
            sha512: None,
            model_id: None,
            manufacturer_name: Vec::new(),
            min_file_version: None,
            max_file_version: None,
            hardware_version_min: None,
            hardware_version_max: None,
            ota_header_string: None,
            force: false,
            release_notes: notes.map(str::to_owned),
        };
        let current = |version: u32| OtaCurrentImage {
            manufacturer_code: 1,
            image_type: 2,
            file_version: version,
            hardware_version: None,
        };
        let initial = json!({
            "installed_version": 9,
            "latest_version": 9,
            "latest_source": null,
            "latest_release_notes": null,
        });

        let available = OtaCheckResult {
            available: true,
            current: current(10),
            available_meta: Some(meta(12, "https://x", Some("notes"))),
        };
        assert_eq!(
            build_update_payload(&json!({}), "", Some(&available), None, None),
            cases["check_available"]["state"]["update"]
        );
        let unavailable = OtaCheckResult {
            available: false,
            current: current(12),
            available_meta: Some(meta(12, "https://x", None)),
        };
        assert_eq!(
            build_update_payload(&json!({}), "", Some(&unavailable), None, None),
            cases["check_unavailable"]["state"]["update"]
        );
        let installed = OtaCheckResult {
            available: false,
            current: current(12),
            available_meta: None,
        };
        assert_eq!(
            build_update_payload(&initial, "", Some(&installed), None, None),
            cases["update_success"]["state"]["update"]
        );
        let installed_10 = OtaCheckResult {
            available: false,
            current: current(10),
            available_meta: None,
        };
        assert_eq!(
            build_update_payload(&initial, "", Some(&installed_10), None, None),
            cases["update_no_image"]["state"]["update"]
        );
        assert_eq!(
            build_update_payload(&initial, "scheduled", None, None, None),
            cases["schedule_default"]["state"]["update"]
        );
        assert_eq!(
            build_update_payload(&initial, "idle", None, None, None),
            cases["unschedule"]["state"]["update"]
        );

        let message = json!({"id": "0x01"});
        let check_data = check_response_data(
            "0x01",
            true,
            false,
            Some(&meta(12, "https://x", Some("notes"))),
        );
        assert_eq!(
            crate::util::utils::get_response(&message, check_data, None),
            cases["check_available"]["response"]["payload"]
        );
        let check_data =
            check_response_data("0x01", false, false, Some(&meta(12, "https://x", None)));
        assert_eq!(
            crate::util::utils::get_response(&message, check_data, None),
            cases["check_unavailable"]["response"]["payload"]
        );
        assert_eq!(
            crate::util::utils::get_response(
                &message,
                update_response_data("0x01", &current(10), &current(12), None, None),
                None,
            ),
            cases["update_success"]["response"]["payload"]
        );
        assert_eq!(
            crate::util::utils::get_response(&message, schedule_response_data("0x01", None), None,),
            cases["schedule_default"]["response"]["payload"]
        );
        assert_eq!(
            crate::util::utils::get_response(
                &message,
                schedule_response_data("0x01", Some("https://example.invalid/fw.ota")),
                None,
            ),
            cases["schedule_url"]["response"]["payload"]
        );
        assert_eq!(
            crate::util::utils::get_response(&message, json!({"id": "0x01"}), None,),
            cases["unschedule"]["response"]["payload"]
        );
    }

    #[test]
    fn firmware_file_names_cannot_escape() {
        assert!(validate_firmware_file_name("fw.ota").is_ok());
        assert!(validate_firmware_file_name("../escape.ota").is_err());
        assert!(validate_firmware_file_name("a/b.ota").is_err());
        assert!(validate_firmware_file_name("..").is_err());
        assert!(validate_firmware_file_name("").is_err());
    }
}
