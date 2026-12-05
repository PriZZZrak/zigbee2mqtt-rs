// Original: .upstream/zigbee2mqtt/lib/model/device.ts
// Upstream revision: zigbee2mqtt 2.14.3 (3c841fdf).

use std::sync::{Arc, Mutex};

use serde_json::{json, Map, Value};
use zigbee_apiarist::controller::database::DeviceType;
use zigbee_apiarist::controller::model::device::{Device as ZhDevice, InterviewState};
use zigbee_apiarist::controller::model::endpoint::Endpoint;

use crate::model::entity::{Entity, EntityId};
use crate::util::settings::Settings;
use zigbee_converters::{DefinitionRef, DefinitionRegistry, Expose};

/// Upstream `LINKQUALITY` expose (`model/device.ts:12-17`).
fn linkquality_expose() -> Expose {
    Expose {
        r#type: "numeric".to_string(),
        name: Some("linkquality".to_string()),
        property: Some("linkquality".to_string()),
        description: Some("Link quality (signal strength)".to_string()),
        access: zigbee_converters::access::STATE,
        category: Some("diagnostic".to_string()),
        unit: Some("lqi".to_string()),
        value_min: Some(0.0),
        value_max: Some(255.0),
        ..Default::default()
    }
}

/// Upstream `Device` (`lib/model/device.ts:16`).
///
/// Converter definitions come from the shared host crate. R1 registers no
/// converter database (AGENTS §5 Q4), so `definition` stays `None` and
/// definition-dependent helpers follow their upstream no-definition branches.
pub struct Device {
    pub zh: Arc<ZhDevice>,
    settings: Arc<Mutex<Settings>>,
    converters: Arc<Mutex<DefinitionRegistry>>,
    definition: Mutex<Option<DefinitionRef>>,
    definition_model_id: Mutex<Option<String>>,
}

impl Device {
    pub fn new(
        zh: Arc<ZhDevice>,
        settings: Arc<Mutex<Settings>>,
        converters: Arc<Mutex<DefinitionRegistry>>,
    ) -> Self {
        Self {
            zh,
            settings,
            converters,
            definition: Mutex::new(None),
            definition_model_id: Mutex::new(None),
        }
    }

    /// Convenience constructor for an empty converter registry (AGENTS §5 Q4
    /// fallback: definition-less devices).
    pub fn without_converters(zh: Arc<ZhDevice>, settings: Arc<Mutex<Settings>>) -> Self {
        Self::new(
            zh,
            settings,
            Arc::new(Mutex::new(DefinitionRegistry::new())),
        )
    }

    /// Upstream `get ieeeAddr()` (`model/device.ts:28`).
    pub fn ieee_addr(&self) -> String {
        self.zh.ieee_addr()
    }

    /// Upstream `get ID()` (`model/device.ts:33`).
    pub fn id(&self) -> String {
        self.zh.ieee_addr()
    }

    /// Upstream `get options()` (`model/device.ts:35`):
    /// `{...settings.get().device_options, ...deviceOptions}`.
    pub fn options(&self) -> Value {
        let settings = self.settings.lock().unwrap();

        let mut options = Map::new();
        if let Some(Value::Object(defaults)) = settings.get().get("device_options").cloned() {
            for (key, value) in defaults {
                options.insert(key, value);
            }
        }

        let device = settings
            .get_device(&self.ieee_addr())
            .unwrap_or_else(|| json!({"friendly_name": self.ieee_addr(), "ID": self.ieee_addr()}));
        if let Value::Object(device) = device {
            for (key, value) in device {
                options.insert(key, value);
            }
        }

        Value::Object(options)
    }

    /// Upstream `get name()` (`model/device.ts:40`).
    pub fn name(&self) -> String {
        if self.zh.r#type() == DeviceType::Coordinator {
            return "Coordinator".to_string();
        }

        self.options()
            .get("friendly_name")
            .and_then(Value::as_str)
            .unwrap_or(&self.ieee_addr())
            .to_string()
    }

    /// Upstream `get isSupported()` (`model/device.ts:43`).
    pub fn is_supported(&self) -> bool {
        self.zh.r#type() == DeviceType::Coordinator
            || self
                .definition()
                .is_some_and(|definition| !definition.generated)
    }

    /// Upstream `definition` field (`model/device.ts:19`).
    pub fn definition(&self) -> Option<DefinitionRef> {
        self.definition.lock().unwrap().clone()
    }

    /// Upstream `resolveDefinition(ignoreCache = false)`
    /// (`model/device.ts:69`). Converter lookup is synchronous in this port, so
    /// the async signature is not needed.
    pub fn resolve_definition(&self, ignore_cache: bool) {
        let model_id = self.zh.model_id();
        let needs_lookup = self.interviewed()
            && (self.definition().is_none()
                || *self.definition_model_id.lock().unwrap() != model_id
                || ignore_cache);

        if !needs_lookup {
            return;
        }

        let found = self
            .converters
            .lock()
            .unwrap()
            .find_by_device(&self.zh, true);
        *self.definition.lock().unwrap() = found;
        *self.definition_model_id.lock().unwrap() = model_id;
    }

    /// Upstream `exposes()` (`model/device.ts:52`).
    pub fn exposes(&self) -> Result<Vec<Expose>, String> {
        let definition = self
            .definition()
            .ok_or_else(|| "Cannot retreive exposes before definition is resolved".to_string())?;

        let mut exposes = definition
            .exposes
            .resolve(&self.zh.gen_basic(), &self.options());
        exposes.push(linkquality_expose());
        Ok(exposes)
    }

    /// Upstream `get otaExtraMetas()` (`model/device.ts:47`).
    pub fn ota_extra_metas(&self) -> Value {
        match self
            .definition()
            .and_then(|definition| definition.ota.clone())
        {
            Some(ota) if ota.is_object() => ota,
            _ => json!({}),
        }
    }

    /// Upstream `get interviewed()` (`model/device.ts:62`).
    pub fn interviewed(&self) -> bool {
        matches!(
            self.zh.interview_state(),
            InterviewState::Successful | InterviewState::Failed
        )
    }

    /// Upstream `ensureInSettings()` (`model/device.ts:93`).
    pub fn ensure_in_settings(&self, settings: &mut Settings) {
        if self.zh.r#type() != DeviceType::Coordinator
            && settings.get_device(&self.ieee_addr()).is_none()
        {
            let _ = settings.add_device(&self.ieee_addr());
        }
    }

    /// Upstream `definition.endpoint(zhDevice)` mapping (name → endpoint ID).
    fn definition_endpoints(&self) -> Vec<(String, u8)> {
        self.definition()
            .map(|definition| definition.endpoint.clone())
            .unwrap_or_default()
    }

    /// Upstream `endpoint(key)` (`model/device.ts:99-114`).
    pub fn endpoint(&self, key: Option<&str>) -> Option<Arc<Endpoint>> {
        let key = key.unwrap_or("default");

        if !key.is_empty() {
            if let Ok(id) = key.parse::<u8>() {
                return self.zh.get_endpoint(id);
            }
        }

        if let Some((_, id)) = self
            .definition_endpoints()
            .into_iter()
            .find(|(name, _)| name == key)
        {
            return self.zh.get_endpoint(id);
        }

        if key == "default" {
            return self.zh.endpoints().first().cloned();
        }

        None
    }

    /// Upstream `endpointName(endpoint)` (`model/device.ts:117-131`).
    pub fn endpoint_name(&self, endpoint: &Endpoint) -> Option<String> {
        let name = self
            .definition_endpoints()
            .into_iter()
            .find(|(_, id)| *id == endpoint.ID)
            .map(|(name, _)| name);
        match name.as_deref() {
            Some("default") | None => None,
            Some(_) => name,
        }
    }

    /// Upstream `getEndpointNames()` (`model/device.ts:135-147`).
    pub fn get_endpoint_names(&self) -> Vec<String> {
        self.definition_endpoints()
            .into_iter()
            .map(|(name, _)| name)
            .filter(|name| name != "default")
            .collect()
    }

    pub fn is_device(&self) -> bool {
        true
    }

    pub fn is_group(&self) -> bool {
        false
    }
}

impl Entity for Device {
    fn resolve_definition(&self, ignore_cache: bool) {
        Device::resolve_definition(self, ignore_cache);
    }

    fn definition(&self) -> Option<DefinitionRef> {
        Device::definition(self)
    }

    fn interviewed(&self) -> bool {
        Device::interviewed(self)
    }

    fn zh_device(&self) -> Option<Arc<ZhDevice>> {
        Some(self.zh.clone())
    }

    fn last_seen(&self) -> Option<u64> {
        self.zh.last_seen()
    }

    fn linkquality(&self) -> Option<u8> {
        self.zh.linkquality()
    }

    fn endpoint(&self, key: Option<&str>) -> Option<Arc<Endpoint>> {
        Device::endpoint(self, key)
    }

    fn endpoint_names(&self) -> Vec<String> {
        Device::get_endpoint_names(self)
    }

    fn endpoint_name(&self, endpoint: &Endpoint) -> Option<String> {
        Device::endpoint_name(self, endpoint)
    }

    fn device_info(&self) -> Option<Value> {
        Some(json!({
            "friendlyName": Device::name(self),
            "model": Device::definition(self).map(|definition| definition.model.clone()),
            "ieeeAddr": self.ieee_addr(),
            "networkAddress": self.zh.network_address(),
            "type": self.zh.r#type().as_str(),
            "manufacturerID": self.zh.manufacturer_id(),
            "powerSource": self.zh.power_source(),
            "applicationVersion": self.zh.application_version(),
            "stackVersion": self.zh.stack_version(),
            "zclVersion": self.zh.zcl_version(),
            "hardwareVersion": self.zh.hardware_version(),
            "dateCode": self.zh.date_code(),
            "softwareBuildID": self.zh.software_build_id(),
            "manufacturerName": self.zh.manufacturer_name().map(|name| name.split('\u{0}').next().unwrap_or_default().to_string()),
        }))
    }

    fn entity_id(&self) -> EntityId {
        EntityId::Ieee(self.ieee_addr())
    }

    fn name(&self) -> String {
        Device::name(self)
    }

    fn options(&self) -> Value {
        Device::options(self)
    }

    fn is_device(&self) -> bool {
        true
    }

    fn event_value(&self) -> Value {
        json!({
            "ID": self.id(),
            "ieeeAddr": self.ieee_addr(),
            "name": Device::name(self),
            "type": self.zh.r#type().as_str(),
        })
    }
}

impl Device {
    /// Upstream `reInterview(eventBus)` (`model/device.ts:74-91`).
    /// Apply the allow-listed fields carried by a converter `device.save()`.
    ///
    /// Upstream persists the whole `Device`; the Rust host only accepts fields
    /// that converters legitimately mutate. Network identity (IEEE, network
    /// address, PAN/channel/keys) is bridge-owned and explicitly rejected.
    pub fn apply_saved_state(&self, operation: &Value) -> Result<(), String> {
        apply_saved_state(&self.zh, operation)
    }

    /// Upstream `reInterview(eventBus)` (`model/device.ts:74-91`).
    pub async fn re_interview(
        self: &Arc<Self>,
        event_bus: Arc<Mutex<crate::event_bus::EventBus>>,
        ignore_cache: bool,
    ) -> Result<(), String> {
        let name = self.name();
        event_bus
            .lock()
            .unwrap()
            .emit_device_interview(json!({"status": "started", "device": self.event_value()}));

        match self.zh.interview(ignore_cache).await {
            Ok(()) => {
                self.resolve_definition(true);
                event_bus.lock().unwrap().emit_device_interview(
                    json!({"status": "successful", "device": self.event_value()}),
                );
                Ok(())
            }
            Err(error) => {
                event_bus.lock().unwrap().emit_device_interview(
                    json!({"status": "failed", "device": self.event_value()}),
                );
                Err(format!(
                    "Interview of '{name}' ({}) failed: {error}",
                    self.ieee_addr()
                ))
            }
        }
    }
}

/// Field/endpoint allow-list for converter `device.save()` calls.
///
/// Allowed: `powerSource`, the genBasic version fields, `dateCode`,
/// `softwareBuildID`, `modelID`, `meta` and endpoint input/output cluster
/// lists. Network identity and unknown fields are rejected explicitly.
pub fn apply_saved_state(zh: &ZhDevice, operation: &Value) -> Result<(), String> {
    if let Some(fields) = operation.get("fields") {
        let fields = fields
            .as_object()
            .ok_or_else(|| "device.save: fields must be an object".to_owned())?;
        for (key, value) in fields {
            match key.as_str() {
                "powerSource" => zh.set_power_source(value.clone()),
                "applicationVersion" => zh.set_application_version(saved_u32(key, value)?),
                "stackVersion" => zh.set_stack_version(saved_u32(key, value)?),
                "hardwareVersion" => zh.set_hardware_version(saved_u32(key, value)?),
                "zclVersion" => zh.set_zcl_version(saved_u32(key, value)?),
                "dateCode" => zh.set_date_code(saved_string(key, value)?),
                "softwareBuildID" => zh.set_software_build_id(saved_string(key, value)?),
                "modelID" => zh.set_model_id(saved_string(key, value)?),
                "meta" => {
                    let meta = value
                        .as_object()
                        .ok_or_else(|| "device.save: meta must be an object".to_owned())?;
                    *zh.meta.lock().unwrap() = Value::Object(meta.clone());
                }
                "ieeeAddr" | "networkAddress" | "nwkAddr" | "nwk" | "panId" | "panID"
                | "channel" | "channelList" | "networkKey" | "extPanId" | "extendedPanId"
                | "trustCenter" | "coordinator" => {
                    return Err(format!(
                        "device.save: field '{key}' is not allowed (network identity is bridge-owned)"
                    ));
                }
                other => {
                    return Err(format!(
                        "device.save: field '{other}' is not allowed by the Rust host"
                    ));
                }
            }
        }
    }
    if let Some(endpoints) = operation.get("endpoints") {
        let endpoints = endpoints
            .as_array()
            .ok_or_else(|| "device.save: endpoints must be an array".to_owned())?;
        for endpoint in endpoints {
            let id = endpoint
                .get("id")
                .and_then(Value::as_u64)
                .ok_or_else(|| "device.save: endpoint.id is required".to_owned())?;
            let id =
                u8::try_from(id).map_err(|_| format!("device.save: invalid endpoint id {id}"))?;
            let target = zh
                .get_endpoint(id)
                .ok_or_else(|| format!("device.save: endpoint {id} does not exist"))?;
            for (field, clusters) in [
                ("inputClusters", &target.input_clusters),
                ("outputClusters", &target.output_clusters),
            ] {
                let Some(values) = endpoint.get(field) else {
                    continue;
                };
                let values = values.as_array().ok_or_else(|| {
                    format!("device.save: endpoint {id} {field} must be an array")
                })?;
                let mut parsed = Vec::with_capacity(values.len());
                for value in values {
                    let value = value.as_u64().ok_or_else(|| {
                        format!("device.save: endpoint {id} {field} must contain numeric ids")
                    })?;
                    parsed.push(u16::try_from(value).map_err(|_| {
                        format!("device.save: endpoint {id} {field} id {value} is out of range")
                    })?);
                }
                *clusters.lock().unwrap() = parsed;
            }
        }
    }
    Ok(())
}

fn saved_u32(field: &str, value: &Value) -> Result<u32, String> {
    value
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| format!("device.save: {field} must be a u32"))
}

fn saved_string(field: &str, value: &Value) -> Result<String, String> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("device.save: {field} must be a string"))
}
