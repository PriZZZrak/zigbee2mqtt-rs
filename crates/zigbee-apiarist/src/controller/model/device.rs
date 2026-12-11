// Original: .upstream/zigbee-herdsman/src/controller/model/device.ts
// Upstream revision: zigbee-herdsman v11.3.0 (f690c77c).
//
// The OTA members (`checkOta` :1592, `updateOta` :1656, `abortOta` :1874,
// `scheduleOta` :1878, `unscheduleOta` :1893, `findMatchingOtaImage` :1530,
// `#waitForOtaCommand` :1495, `#notifyOta` :1582) are ported below. The
// per-device OTA session is implemented in `OtaSession`; the bridge extension
// supplies the already-fetched index/image.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use serde_json::{json, Map, Value};

use crate::adapter::events::ZclPayload;
use crate::controller::database::{DeviceType, EntityType};
use crate::controller::helpers::ota::{
    self, OtaCheckResult, OtaCurrentImage, OtaDataSettings, OtaExtraMetas, OtaImage, OtaImageMeta,
    OtaSource,
};
use crate::controller::helpers::zcl_transaction_sequence_number;
use crate::controller::model::endpoint::{BindInternal, Endpoint, Options};
use crate::controller::model::entity::Entity;
use crate::controller::tstype::{KeyValue, SendPolicy};
use crate::utils::logger::logger;
use crate::utils::time_service::TimeService;
use crate::utils::wait::wait;
use crate::zspec::consts::ZIGBEE_REVISION;
use crate::zspec::enums::BroadcastAddress;
use crate::zspec::zcl::definition::status::Status;
use crate::zspec::zcl::utils::Cluster;
use crate::zspec::zcl::utils::{CustomClusters, Utils};
use crate::zspec::zcl::zcl_frame::try_from_buffer;
use crate::zspec::zcl::zcl_frame::Frame;
use crate::zspec::zcl::zcl_header::Direction;
use crate::zspec::zcl::zcl_header::FrameType;
use crate::zspec::zdo::buffalo_zdo::BuffaloZdo;
use crate::zspec::zdo::definition::clusters::ClusterId;
use crate::zspec::zdo::definition::consts::WITHOUT_REJOIN;
use crate::zspec::zdo::definition::status::Status as ZdoStatus;

const NS: &str = "zh:controller:device";

const INTERVIEW_GENBASIC_ATTRIBUTES: [&str; 9] = [
    "modelId",
    "manufacturerName",
    "powerSource",
    "zclVersion",
    "appVersion",
    "stackVersion",
    "hwVersion",
    "dateCode",
    "swBuildId",
];

const GEN_BASIC_CLUSTER_ID: u16 = 0x0000;
const GEN_TIME_CLUSTER_ID: u16 = 0x000a;
const GEN_POLL_CTRL_CLUSTER_ID: u16 = 0x0020;

/// Upstream `InterviewState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterviewState {
    Pending,
    InProgress,
    Successful,
    Failed,
}

impl InterviewState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::InProgress => "IN_PROGRESS",
            Self::Successful => "SUCCESSFUL",
            Self::Failed => "FAILED",
        }
    }

    fn from_str(value: &str) -> Option<Self> {
        Some(match value {
            "PENDING" => Self::Pending,
            "IN_PROGRESS" => Self::InProgress,
            "SUCCESSFUL" => Self::Successful,
            "FAILED" => Self::Failed,
            _ => return None,
        })
    }
}

type CustomReadResponse = Box<dyn Fn(&Frame, &Endpoint) -> bool + Send + Sync>;

static DEVICES: OnceLock<RwLock<HashMap<String, Arc<Device>>>> = OnceLock::new();
static DELETED_DEVICES: OnceLock<RwLock<HashMap<String, Arc<Device>>>> = OnceLock::new();
static NWK_TO_IEEE: OnceLock<RwLock<HashMap<u16, String>>> = OnceLock::new();
static LOADED: AtomicBool = AtomicBool::new(false);

fn devices_slot() -> &'static RwLock<HashMap<String, Arc<Device>>> {
    DEVICES.get_or_init(|| RwLock::new(HashMap::new()))
}

fn deleted_slot() -> &'static RwLock<HashMap<String, Arc<Device>>> {
    DELETED_DEVICES.get_or_init(|| RwLock::new(HashMap::new()))
}

fn nwk_slot() -> &'static RwLock<HashMap<u16, String>> {
    NWK_TO_IEEE.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Upstream `Device`.
pub struct Device {
    id: u64,
    gen_basic: Mutex<Map<String, Value>>,
    endpoints: Mutex<Vec<Arc<Endpoint>>>,
    ieee_addr: Mutex<String>,
    interview_state: Mutex<InterviewState>,
    last_seen: Mutex<Option<u64>>,
    manufacturer_id: Mutex<Option<u16>>,
    network_address: Mutex<u16>,
    r#type: Mutex<DeviceType>,
    linkquality: Mutex<Option<u8>>,
    skip_default_response: AtomicBool,
    custom_read_response: Mutex<Option<CustomReadResponse>>,
    last_default_response_sequence_number: Mutex<Option<u8>>,
    last_default_response_time: Mutex<u64>,
    checkin_interval: Mutex<Option<u64>>,
    pending_request_timeout: Mutex<u64>,
    custom_clusters: Mutex<CustomClusters>,
    gp_security_key: Mutex<Option<Vec<u8>>>,
    ota_in_progress: AtomicBool,
    scheduled_ota: Mutex<Option<OtaSource>>,
    ota_abort: Mutex<Option<Arc<AtomicBool>>>,
    pub meta: Mutex<KeyValue>,
    listeners: Mutex<Vec<Arc<dyn Fn(&crate::controller::events::ControllerEvent) + Send + Sync>>>,
}

impl Device {
    #[allow(clippy::too_many_arguments)]
    fn new(
        id: u64,
        r#type: DeviceType,
        ieee_addr: String,
        network_address: u16,
        manufacturer_id: Option<u16>,
        endpoints: Vec<Arc<Endpoint>>,
        manufacturer_name: Option<String>,
        power_source: Option<String>,
        model_id: Option<String>,
        application_version: Option<u32>,
        stack_version: Option<u32>,
        zcl_version: Option<u32>,
        hardware_version: Option<u32>,
        date_code: Option<String>,
        software_build_id: Option<String>,
        interview_state: InterviewState,
        meta: KeyValue,
        last_seen: Option<u64>,
        checkin_interval: Option<u64>,
        pending_request_timeout: u64,
        gp_security_key: Option<Vec<u8>>,
    ) -> Self {
        let mut gen_basic = Map::new();
        if let Some(value) = manufacturer_name {
            gen_basic.insert("manufacturerName".to_string(), json!(value));
        }
        let power_source_name = power_source.unwrap_or_else(|| "Unknown".to_string());
        // Upstream `this.powerSource = powerSource ?? Zcl.PowerSource.Unknown`
        // stores the numeric enum value in `genBasic.powerSource`.
        let power_source_code = crate::zspec::zcl::definition::consts::power_sources()
            .into_iter()
            .find_map(|(code, name)| (name == power_source_name).then_some(code))
            .unwrap_or(0);
        gen_basic.insert("powerSource".to_string(), json!(power_source_code));
        if let Some(value) = model_id {
            gen_basic.insert("modelId".to_string(), json!(value));
        }
        if let Some(value) = application_version {
            gen_basic.insert("appVersion".to_string(), json!(value));
        }
        if let Some(value) = stack_version {
            gen_basic.insert("stackVersion".to_string(), json!(value));
        }
        if let Some(value) = zcl_version {
            gen_basic.insert("zclVersion".to_string(), json!(value));
        }
        if let Some(value) = hardware_version {
            gen_basic.insert("hwVersion".to_string(), json!(value));
        }
        if let Some(value) = date_code {
            gen_basic.insert("dateCode".to_string(), json!(value));
        }
        if let Some(value) = software_build_id {
            gen_basic.insert("swBuildId".to_string(), json!(value));
        }
        Self {
            id,
            gen_basic: Mutex::new(gen_basic),
            endpoints: Mutex::new(endpoints),
            ieee_addr: Mutex::new(ieee_addr),
            interview_state: Mutex::new(interview_state),
            last_seen: Mutex::new(last_seen),
            manufacturer_id: Mutex::new(manufacturer_id),
            network_address: Mutex::new(network_address),
            r#type: Mutex::new(r#type),
            linkquality: Mutex::new(None),
            skip_default_response: AtomicBool::new(false),
            custom_read_response: Mutex::new(None),
            last_default_response_sequence_number: Mutex::new(None),
            last_default_response_time: Mutex::new(0),
            checkin_interval: Mutex::new(checkin_interval),
            pending_request_timeout: Mutex::new(pending_request_timeout),
            custom_clusters: Mutex::new(CustomClusters::empty()),
            gp_security_key: Mutex::new(gp_security_key),
            ota_in_progress: AtomicBool::new(false),
            scheduled_ota: Mutex::new(None),
            ota_abort: Mutex::new(None),
            meta: Mutex::new(meta),
            listeners: Mutex::new(Vec::new()),
        }
    }

    /// Upstream `device.on(event, listener)`.
    pub fn on<F>(&self, listener: F)
    where
        F: Fn(&crate::controller::events::ControllerEvent) + Send + Sync + 'static,
    {
        self.listeners.lock().unwrap().push(Arc::new(listener));
    }

    /// Upstream `device.emit(event, ...args)`.
    pub fn emit(&self, event: &crate::controller::events::ControllerEvent) {
        let listeners = self.listeners.lock().unwrap().clone();
        for listener in listeners {
            listener(event);
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn ieee_addr(&self) -> String {
        self.ieee_addr.lock().unwrap().clone()
    }

    pub fn set_ieee_addr(&self, ieee_addr: String) {
        *self.ieee_addr.lock().unwrap() = ieee_addr;
    }

    pub fn network_address(&self) -> u16 {
        *self.network_address.lock().unwrap()
    }

    pub fn set_network_address(&self, address: u16) {
        let old = {
            let mut current = self.network_address.lock().unwrap();
            let old = *current;
            *current = address;
            old
        };
        {
            let mut cache = nwk_slot().write().unwrap();
            cache.remove(&old);
            cache.insert(address, self.ieee_addr());
        }
        for endpoint in self.endpoints() {
            *endpoint.device_network_address.lock().unwrap() = address;
        }
    }

    pub fn r#type(&self) -> DeviceType {
        *self.r#type.lock().unwrap()
    }

    pub fn set_type(&self, r#type: DeviceType) {
        *self.r#type.lock().unwrap() = r#type;
    }

    pub fn interview_state(&self) -> InterviewState {
        *self.interview_state.lock().unwrap()
    }

    pub fn last_seen(&self) -> Option<u64> {
        *self.last_seen.lock().unwrap()
    }

    pub fn manufacturer_id(&self) -> Option<u16> {
        *self.manufacturer_id.lock().unwrap()
    }

    pub fn linkquality(&self) -> Option<u8> {
        *self.linkquality.lock().unwrap()
    }

    pub fn set_linkquality(&self, value: u8) {
        *self.linkquality.lock().unwrap() = Some(value);
    }

    pub fn skip_default_response(&self) -> bool {
        self.skip_default_response.load(Ordering::SeqCst)
    }

    pub fn set_skip_default_response(&self, value: bool) {
        self.skip_default_response.store(value, Ordering::SeqCst);
    }

    pub fn set_custom_read_response(
        &self,
        callback: Option<Box<dyn Fn(&Frame, &Endpoint) -> bool + Send + Sync>>,
    ) {
        *self.custom_read_response.lock().unwrap() = callback;
    }

    pub fn checkin_interval(&self) -> Option<u64> {
        *self.checkin_interval.lock().unwrap()
    }

    pub fn set_checkin_interval(&self, value: Option<u64>) {
        *self.checkin_interval.lock().unwrap() = value;
        // Upstream's setter recomputes the pending request timeout.
        self.reset_pending_request_timeout();
    }

    pub fn pending_request_timeout(&self) -> u64 {
        *self.pending_request_timeout.lock().unwrap()
    }

    pub fn set_pending_request_timeout(&self, value: u64) {
        *self.pending_request_timeout.lock().unwrap() = value;
    }

    pub fn custom_clusters(&self) -> CustomClusters {
        self.custom_clusters.lock().unwrap().clone()
    }

    pub fn gp_security_key(&self) -> Option<Vec<u8>> {
        self.gp_security_key.lock().unwrap().clone()
    }

    pub fn gen_basic(&self) -> Value {
        Value::Object(self.gen_basic.lock().unwrap().clone())
    }

    pub fn endpoints(&self) -> Vec<Arc<Endpoint>> {
        self.endpoints.lock().unwrap().clone()
    }

    pub fn application_version(&self) -> Option<u64> {
        self.gen_basic
            .lock()
            .unwrap()
            .get("appVersion")
            .and_then(Value::as_u64)
    }
    pub fn set_application_version(&self, value: u32) {
        self.gen_basic
            .lock()
            .unwrap()
            .insert("appVersion".to_string(), json!(value));
    }
    pub fn date_code(&self) -> Option<String> {
        self.gen_basic
            .lock()
            .unwrap()
            .get("dateCode")
            .and_then(Value::as_str)
            .map(str::to_string)
    }
    pub fn set_date_code(&self, value: String) {
        self.gen_basic
            .lock()
            .unwrap()
            .insert("dateCode".to_string(), json!(value));
    }
    pub fn hardware_version(&self) -> Option<u64> {
        self.gen_basic
            .lock()
            .unwrap()
            .get("hwVersion")
            .and_then(Value::as_u64)
    }
    pub fn set_hardware_version(&self, value: u32) {
        self.gen_basic
            .lock()
            .unwrap()
            .insert("hwVersion".to_string(), json!(value));
    }
    pub fn manufacturer_name(&self) -> Option<String> {
        self.gen_basic
            .lock()
            .unwrap()
            .get("manufacturerName")
            .and_then(Value::as_str)
            .map(str::to_string)
    }
    pub fn set_manufacturer_name(&self, value: Option<String>) {
        let mut gen_basic = self.gen_basic.lock().unwrap();
        match value {
            Some(value) => {
                gen_basic.insert("manufacturerName".to_string(), json!(value));
            }
            None => {
                gen_basic.remove("manufacturerName");
            }
        }
    }
    pub fn model_id(&self) -> Option<String> {
        self.gen_basic
            .lock()
            .unwrap()
            .get("modelId")
            .and_then(Value::as_str)
            .map(str::to_string)
    }
    pub fn set_model_id(&self, value: String) {
        self.gen_basic
            .lock()
            .unwrap()
            .insert("modelId".to_string(), json!(value));
    }
    pub fn power_source(&self) -> Option<String> {
        self.gen_basic
            .lock()
            .unwrap()
            .get("powerSource")
            .and_then(|value| {
                value.as_str().map(str::to_string).or_else(|| {
                    value.as_u64().map(|code| {
                        crate::zspec::zcl::definition::consts::power_sources()
                            .get(&(code as u8))
                            .copied()
                            .unwrap_or("Unknown")
                            .to_string()
                    })
                })
            })
    }
    pub fn set_power_source(&self, source: Value) {
        let mut gen_basic = self.gen_basic.lock().unwrap();
        if let Some(number) = source.as_u64() {
            gen_basic.insert("powerSource".to_string(), json!(number & !(1 << 7)));
        } else if let Some(name) = source.as_str() {
            for (key, value) in crate::zspec::zcl::definition::consts::power_sources() {
                if value == name {
                    gen_basic.insert("powerSource".to_string(), json!(key));
                    break;
                }
            }
        }
    }
    pub fn software_build_id(&self) -> Option<String> {
        self.gen_basic
            .lock()
            .unwrap()
            .get("swBuildId")
            .and_then(Value::as_str)
            .map(str::to_string)
    }
    pub fn set_software_build_id(&self, value: String) {
        self.gen_basic
            .lock()
            .unwrap()
            .insert("swBuildId".to_string(), json!(value));
    }
    pub fn stack_version(&self) -> Option<u64> {
        self.gen_basic
            .lock()
            .unwrap()
            .get("stackVersion")
            .and_then(Value::as_u64)
    }
    pub fn set_stack_version(&self, value: u32) {
        self.gen_basic
            .lock()
            .unwrap()
            .insert("stackVersion".to_string(), json!(value));
    }
    pub fn zcl_version(&self) -> Option<u64> {
        self.gen_basic
            .lock()
            .unwrap()
            .get("zclVersion")
            .and_then(Value::as_u64)
    }
    pub fn set_zcl_version(&self, value: u32) {
        self.gen_basic
            .lock()
            .unwrap()
            .insert("zclVersion".to_string(), json!(value));
    }
    pub fn update_gen_basic(&self, data: Value) {
        let mut gen_basic = self.gen_basic.lock().unwrap();
        if let Some(object) = data.as_object() {
            for (key, value) in object {
                gen_basic.insert(key.clone(), value.clone());
            }
        }
    }

    pub fn reset_transient(&self, cache: bool) {
        *self.last_default_response_sequence_number.lock().unwrap() = None;
        *self.last_default_response_time.lock().unwrap() = 0;
        if cache {
            *self.checkin_interval.lock().unwrap() = None;
            *self.pending_request_timeout.lock().unwrap() = 0;
        }
    }

    pub fn create_endpoint(&self, id: u8) -> Result<Arc<Endpoint>, String> {
        if self.get_endpoint(id).is_some() {
            return Err(format!(
                "Device '{}' already has an endpoint '{id}'",
                self.ieee_addr()
            ));
        }
        let endpoint = Endpoint::create(
            id,
            None,
            None,
            Vec::new(),
            Vec::new(),
            self.network_address(),
            &self.ieee_addr(),
        );
        self.endpoints.lock().unwrap().push(endpoint.clone());
        self.save(true);
        Ok(endpoint)
    }

    pub fn change_ieee_address(self: &Arc<Self>, ieee_addr: String) {
        let old = self.ieee_addr();
        devices_slot().write().unwrap().remove(&old);
        self.set_ieee_addr(ieee_addr.clone());
        devices_slot()
            .write()
            .unwrap()
            .insert(ieee_addr.clone(), self.arc_self());
        nwk_slot()
            .write()
            .unwrap()
            .insert(self.network_address(), ieee_addr.clone());
        for endpoint in self.endpoints() {
            *endpoint.device_ieee_address.lock().unwrap() = ieee_addr.clone();
        }
        self.save(true);
    }

    pub fn get_endpoint(&self, id: u8) -> Option<Arc<Endpoint>> {
        self.endpoints
            .lock()
            .unwrap()
            .iter()
            .find(|endpoint| endpoint.ID == id)
            .cloned()
    }

    pub fn get_endpoint_by_device_type(&self, device_type: &str) -> Option<Arc<Endpoint>> {
        let device_id = crate::zspec::zcl::definition::consts::endpoint_device_type()
            .get(device_type)
            .copied();
        self.endpoints
            .lock()
            .unwrap()
            .iter()
            .find(|endpoint| *endpoint.device_id.lock().unwrap() == device_id)
            .cloned()
    }

    pub fn implicit_checkin(&self) {
        for endpoint in self.endpoints() {
            tokio::spawn(async move {
                endpoint.send_pending_requests(false).await;
            });
        }
    }

    pub fn update_last_seen(&self) {
        *self.last_seen.lock().unwrap() = Some(crate::utils::datetime::now_ms());
    }

    /// Upstream `device.lastSeen = value` (public mutable field).
    pub fn set_last_seen(&self, value: Option<u64>) {
        *self.last_seen.lock().unwrap() = value;
    }

    fn reset_pending_request_timeout(&self) {
        let interval = self.checkin_interval().unwrap_or(0);
        *self.pending_request_timeout.lock().unwrap() = interval * 1000;
    }

    fn has_pending_requests(&self) -> bool {
        self.endpoints()
            .iter()
            .any(|endpoint| endpoint.has_pending_requests())
    }

    pub fn is_deleted(&self) -> bool {
        deleted_slot()
            .read()
            .unwrap()
            .contains_key(&self.ieee_addr())
    }

    /// Upstream `onZclData(dataPayload, frame, endpoint, defaultResponse)`.
    pub async fn on_zcl_data(
        &self,
        data_payload: &crate::adapter::events::ZclPayload,
        frame: Option<&Frame>,
        endpoint: &Arc<Endpoint>,
        default_response: Option<u8>,
    ) -> Result<(), String> {
        if !devices_slot()
            .read()
            .unwrap()
            .contains_key(&self.ieee_addr())
        {
            return Ok(());
        }
        if self.r#type() == DeviceType::GreenPower {
            return Ok(());
        }

        let Some(frame) = frame else {
            let Some(header) = data_payload.header else {
                return Ok(());
            };
            if !data_payload.was_broadcast
                && !(header.is_global()
                    && header.command_identifier
                        == crate::zspec::zcl::definition::foundation::Foundation::defaultRsp.ID)
            {
                self.send_default_response(
                    endpoint,
                    data_payload.cluster_id,
                    &header,
                    default_response.unwrap_or(Status::SUCCESS as u8),
                )
                .await;
            }
            return Ok(());
        };

        let header = frame.header;
        let command = &frame.command;
        let cluster = &frame.cluster;
        // Upstream only checks broadcast/response here; `disableDefaultResponse`
        // is applied later, where a non-SUCCESS status still gets a response
        // (device.ts:394, :588-597).
        let mut send_default_response = !data_payload.was_broadcast && command.response.is_none();
        let mut default_response_status = default_response.unwrap_or(Status::SUCCESS as u8);

        if header.is_global() {
            match command.name.as_str() {
                "read" => {
                    let custom_hit = {
                        let custom = self.custom_read_response.lock().unwrap();
                        custom
                            .as_ref()
                            .is_some_and(|callback| callback(frame, endpoint))
                    };
                    if custom_hit {
                        return Ok(());
                    }

                    let mut response = Map::new();
                    match data_payload.cluster_id {
                        GEN_TIME_CLUSTER_ID => {
                            let mut time_service = TimeService::new(
                                &std::env::var("TZ").unwrap_or_else(|_| "UTC".to_string()),
                                crate::utils::datetime::now_ms() / 1000,
                            );
                            let time_attrs = time_service.get_time_cluster_attributes();
                            let time_json = json!({
                                "time": time_attrs.time,
                                "timeStatus": time_attrs.time_status,
                                "timeZone": time_attrs.time_zone,
                                "dstStart": time_attrs.dst_start,
                                "dstEnd": time_attrs.dst_end,
                                "dstShift": time_attrs.dst_shift,
                                "standardTime": time_attrs.standard_time,
                                "localTime": time_attrs.local_time,
                                "lastSetTime": time_attrs.last_set_time,
                                "validUntilTime": time_attrs.valid_until_time,
                            });
                            for entry in frame.payload.as_array().cloned().unwrap_or_default() {
                                let attr_id =
                                    entry.get("attrId").and_then(Value::as_u64).unwrap_or(0) as u16;
                                let name = Utils::get_cluster_attribute(
                                    cluster,
                                    attr_id as u32,
                                    self.manufacturer_id(),
                                )
                                .map(|attribute| attribute.name);
                                if let Some(name) = name {
                                    response.insert(
                                        name.clone(),
                                        time_json.get(&name).cloned().unwrap_or(Value::Null),
                                    );
                                } else {
                                    response.insert(
                                        attr_id.to_string(),
                                        json!({"value": null, "type": 0x00}),
                                    );
                                }
                            }
                        }
                        GEN_BASIC_CLUSTER_ID => {
                            for entry in frame.payload.as_array().cloned().unwrap_or_default() {
                                let attr_id =
                                    entry.get("attrId").and_then(Value::as_u64).unwrap_or(0) as u16;
                                let attribute = Utils::get_cluster_attribute(
                                    cluster,
                                    attr_id as u32,
                                    self.manufacturer_id(),
                                );
                                match attribute.and_then(|attribute| attribute.default) {
                                    Some(default) => {
                                        let name = Utils::get_cluster_attribute(
                                            cluster,
                                            attr_id as u32,
                                            self.manufacturer_id(),
                                        )
                                        .map(|attribute| attribute.name)
                                        .unwrap_or_default();
                                        response.insert(name, default.to_json());
                                    }
                                    None => {
                                        response.insert(
                                            attr_id.to_string(),
                                            json!({"value": null, "type": 0x00}),
                                        );
                                    }
                                }
                            }
                        }
                        _ => {
                            for entry in frame.payload.as_array().cloned().unwrap_or_default() {
                                let attr_id =
                                    entry.get("attrId").and_then(Value::as_u64).unwrap_or(0);
                                response.insert(
                                    attr_id.to_string(),
                                    json!({"value": null, "type": 0x00}),
                                );
                            }
                        }
                    }

                    if let Err(error) = endpoint
                        .read_response(
                            Value::from(cluster.ID),
                            header.transaction_sequence_number,
                            Value::Object(response),
                            Some(crate::controller::model::endpoint::Options {
                                src_endpoint: Some(data_payload.destination_endpoint),
                                ..Default::default()
                            }),
                        )
                        .await
                    {
                        logger().error(
                            &format!("Read response to {} failed ({error})", self.ieee_addr()),
                            NS,
                        );
                    }
                }
                "defaultRsp" => {
                    send_default_response = false;
                }
                _ => {}
            }
        } else if header.is_specific() {
            match cluster.name.as_str() {
                "ssIasZone" => {
                    if command.name == "enrollReq" {
                        logger().debug(
                            &format!("IAS - '{}' responding to enroll response", self.ieee_addr()),
                            NS,
                        );
                        match endpoint
                            .command(
                                Value::from("ssIasZone"),
                                Value::from("enrollRsp"),
                                json!({"enrollrspcode": 0, "zoneid": 23}),
                                Some(crate::controller::model::endpoint::Options {
                                    transaction_sequence_number: Some(
                                        header.transaction_sequence_number,
                                    ),
                                    disable_default_response: Some(true),
                                    ..Default::default()
                                }),
                            )
                            .await
                        {
                            Ok(_) => send_default_response = false,
                            Err(error) => {
                                logger().error(
                                    &format!(
                                        "Handling of IAS zone enroll for {} failed ({error})",
                                        self.ieee_addr()
                                    ),
                                    NS,
                                );
                                default_response_status = Status::FAILURE as u8;
                            }
                        }
                    }
                }
                "genPollCtrl" => {
                    if command.name == "checkin" {
                        let mut started_fast_polling = false;
                        let result: Result<(), String> = async {
                            if self.has_pending_requests() || self.checkin_interval().is_none() {
                                logger().debug(
                                    &format!(
                                        "check-in from {}: accepting fast-poll",
                                        self.ieee_addr()
                                    ),
                                    NS,
                                );
                                endpoint
                                    .command(
                                        Value::from("genPollCtrl"),
                                        Value::from("checkinRsp"),
                                        json!({"startFastPolling": 1, "fastPollTimeout": 0}),
                                        Some(crate::controller::model::endpoint::Options {
                                            transaction_sequence_number: Some(
                                                header.transaction_sequence_number,
                                            ),
                                            disable_default_response: Some(true),
                                            send_policy: Some(
                                                crate::controller::tstype::SendPolicy::Immediate,
                                            ),
                                            ..Default::default()
                                        }),
                                    )
                                    .await?;
                                started_fast_polling = true;

                                if self.checkin_interval().is_none() {
                                    let poll_period = endpoint
                                        .read(
                                            Value::from("genPollCtrl"),
                                            json!(["checkinInterval"]),
                                            Some(crate::controller::model::endpoint::Options {
                                                send_policy: Some(
                                                    crate::controller::tstype::SendPolicy::Immediate,
                                                ),
                                                ..Default::default()
                                            }),
                                        )
                                        .await?;
                                    let interval = poll_period
                                        .get("checkinInterval")
                                        .and_then(Value::as_u64)
                                        .unwrap_or(0)
                                        / 4;
                                    self.set_checkin_interval(Some(interval));
                                    self.reset_pending_request_timeout();
                                    logger().debug(
                                        &format!(
                                            "Request Queue ({}): default expiration timeout set to {}",
                                            self.ieee_addr(),
                                            self.pending_request_timeout()
                                        ),
                                        NS,
                                    );
                                }
                                for endpoint in self.endpoints() {
                                    endpoint.send_pending_requests(true).await;
                                }
                            } else {
                                logger().debug(
                                    &format!(
                                        "check-in from {}: declining fast-poll",
                                        self.ieee_addr()
                                    ),
                                    NS,
                                );
                                endpoint
                                    .command(
                                        Value::from("genPollCtrl"),
                                        Value::from("checkinRsp"),
                                        json!({"startFastPolling": 0, "fastPollTimeout": 0}),
                                        Some(crate::controller::model::endpoint::Options {
                                            transaction_sequence_number: Some(
                                                header.transaction_sequence_number,
                                            ),
                                            disable_default_response: Some(true),
                                            send_policy: Some(
                                                crate::controller::tstype::SendPolicy::Immediate,
                                            ),
                                            ..Default::default()
                                        }),
                                    )
                                    .await?;
                            }
                            send_default_response = false;
                            Ok(())
                        }
                        .await;
                        if let Err(error) = result {
                            logger().error(
                                &format!(
                                    "Handling of poll check-in from {} failed ({error})",
                                    self.ieee_addr()
                                ),
                                NS,
                            );
                            default_response_status = Status::FAILURE as u8;
                        }
                        if started_fast_polling {
                            logger().debug(
                                &format!("check-in from {}: stopping fast-poll", self.ieee_addr()),
                                NS,
                            );
                            if let Err(error) = endpoint
                                .command(
                                    Value::from("genPollCtrl"),
                                    Value::from("fastPollStop"),
                                    json!({}),
                                    Some(crate::controller::model::endpoint::Options {
                                        send_policy: Some(
                                            crate::controller::tstype::SendPolicy::Immediate,
                                        ),
                                        ..Default::default()
                                    }),
                                )
                                .await
                            {
                                logger().error(
                                    &format!(
                                        "Failed to stop fast poll for {} ({error})",
                                        self.ieee_addr()
                                    ),
                                    NS,
                                );
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        if send_default_response {
            self.send_default_response(
                endpoint,
                cluster.ID as u16,
                &header,
                default_response_status,
            )
            .await;
        }
        Ok(())
    }

    /// Upstream `sendDefaultResponse(...)`.
    async fn send_default_response(
        &self,
        endpoint: &Arc<Endpoint>,
        cluster_id: u16,
        header: &crate::zspec::zcl::zcl_header::Header,
        status: u8,
    ) {
        let disable_tuya_default_response = self
            .manufacturer_name()
            .is_some_and(|name| name.starts_with("_TZ"))
            && std::env::var("DISABLE_TUYA_DEFAULT_RESPONSE").is_ok();
        // Time-limited: a device that does not increment its transaction
        // sequence number on retransmit would otherwise be answered once and
        // keep retransmitting forever (upstream `DEFAULT_RESPONSE_DUPLICATE_WINDOW`).
        let now = crate::utils::datetime::now_ms();
        let already_responded = *self.last_default_response_sequence_number.lock().unwrap()
            == Some(header.transaction_sequence_number)
            && now.saturating_sub(*self.last_default_response_time.lock().unwrap()) < 8000;

        if !self.skip_default_response()
            && (!header.frame_control.disable_default_response || status != Status::SUCCESS as u8)
            && !already_responded
            && !disable_tuya_default_response
        {
            if let Err(error) = endpoint
                .default_response(
                    header.command_identifier,
                    status,
                    cluster_id,
                    header.transaction_sequence_number,
                    Some(crate::controller::model::endpoint::Options {
                        direction: Some(
                            if header.frame_control.direction == Direction::CLIENT_TO_SERVER {
                                Direction::SERVER_TO_CLIENT as u8
                            } else {
                                Direction::CLIENT_TO_SERVER as u8
                            },
                        ),
                        ..Default::default()
                    }),
                )
                .await
            {
                logger().debug(
                    &format!("Default response to {} failed ({error})", self.ieee_addr()),
                    NS,
                );
            } else {
                *self.last_default_response_sequence_number.lock().unwrap() =
                    Some(header.transaction_sequence_number);
                *self.last_default_response_time.lock().unwrap() = now;
            }
        }
    }

    /// Upstream `resetCache()`.
    /// Test support: current runtime cache size (upstream `Device.devices.size`).
    pub fn cache_len() -> usize {
        devices_slot().read().unwrap().len()
    }

    /// Test support: deleted cache size (upstream `Device.deletedDevices.size`).
    pub fn deleted_cache_len() -> usize {
        deleted_slot().read().unwrap().len()
    }

    pub fn reset_cache() {
        devices_slot().write().unwrap().clear();
        LOADED.store(false, Ordering::SeqCst);
        deleted_slot().write().unwrap().clear();
        nwk_slot().write().unwrap().clear();
    }

    /// Upstream `fromDatabaseEntry(entry)`. Exposed for tests, which call it
    /// directly with an invalid (group) entry like upstream does.
    pub fn from_database_entry(entry: &Value) -> Arc<Device> {
        if entry.get("type").and_then(Value::as_str) == Some("Group") {
            panic!("Cannot load device from group");
        }
        let network_address = entry.get("nwkAddr").and_then(Value::as_u64).unwrap_or(0) as u16;
        let ieee_addr = entry
            .get("ieeeAddr")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let mut endpoints = Vec::new();
        if let Some(map) = entry.get("endpoints").and_then(Value::as_object) {
            for (_, record) in map {
                endpoints.push(Endpoint::from_database_record(
                    record,
                    network_address,
                    &ieee_addr,
                ));
            }
        }
        let checkin_interval = entry.get("checkinInterval").and_then(Value::as_u64);
        let mut pending_request_timeout = 0u64;
        if endpoints.iter().any(|endpoint| {
            endpoint
                .input_clusters
                .lock()
                .unwrap()
                .contains(&GEN_POLL_CTRL_CLUSTER_ID)
        }) {
            pending_request_timeout = 86_400_000;
        }
        if let Some(interval) = checkin_interval {
            pending_request_timeout = interval * 1000;
        }
        logger().debug(
            &format!("Request Queue ({ieee_addr}): default expiration timeout set to {pending_request_timeout}"),
            NS,
        );

        let interview_state = match entry.get("interviewState").and_then(Value::as_str) {
            Some(value) => InterviewState::from_str(value).unwrap_or(InterviewState::Pending),
            None => {
                if entry
                    .get("interviewCompleted")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    InterviewState::Successful
                } else {
                    InterviewState::Failed
                }
            }
        };

        let r#type = match entry
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("Unknown")
        {
            "Coordinator" => DeviceType::Coordinator,
            "Router" => DeviceType::Router,
            "EndDevice" => DeviceType::EndDevice,
            "GreenPower" => DeviceType::GreenPower,
            _ => DeviceType::Unknown,
        };
        let value_str = |key: &str| entry.get(key).and_then(Value::as_str).map(str::to_string);
        let value_u32 = |key: &str| entry.get(key).and_then(Value::as_u64).map(|v| v as u32);
        let gp_security_key = entry
            .get("gpSecurityKey")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_u64)
                    .map(|v| v as u8)
                    .collect::<Vec<_>>()
            });

        Arc::new(Self::new(
            entry.get("id").and_then(Value::as_u64).unwrap_or(0),
            r#type,
            ieee_addr,
            network_address,
            entry
                .get("manufId")
                .and_then(Value::as_u64)
                .map(|v| v as u16),
            endpoints,
            value_str("manufName"),
            value_str("powerSource"),
            value_str("modelId"),
            value_u32("appVersion"),
            value_u32("stackVersion"),
            value_u32("zclVersion"),
            value_u32("hwVersion"),
            value_str("dateCode"),
            value_str("swBuildId"),
            interview_state,
            entry.get("meta").cloned().unwrap_or_else(|| json!({})),
            entry.get("lastSeen").and_then(Value::as_u64),
            checkin_interval,
            pending_request_timeout,
            gp_security_key,
        ))
    }

    fn to_database_entry(&self) -> Value {
        let endpoints = self.endpoints();
        let ep_list = endpoints
            .iter()
            .map(|endpoint| endpoint.ID)
            .collect::<Vec<_>>();
        let mut endpoint_map = Map::new();
        for endpoint in &endpoints {
            endpoint_map.insert(endpoint.ID.to_string(), endpoint.to_database_record());
        }
        let interview_state = self.interview_state();
        // Upstream `toDatabaseEntry()` returns every property, and
        // `JSON.stringify` drops the ones whose value is `undefined`. Build the
        // map explicitly so absent optional fields are omitted (not `null`),
        // and keep the upstream property order for byte-identical output.
        let mut entry = Map::new();
        entry.insert("id".to_string(), json!(self.id));
        entry.insert("type".to_string(), json!(self.r#type().as_str()));
        entry.insert("ieeeAddr".to_string(), json!(self.ieee_addr()));
        entry.insert("nwkAddr".to_string(), json!(self.network_address()));
        insert_some(
            &mut entry,
            "manufId",
            self.manufacturer_id().map(Value::from),
        );
        insert_some(
            &mut entry,
            "manufName",
            self.manufacturer_name().map(Value::from),
        );
        insert_some(
            &mut entry,
            "powerSource",
            self.power_source_for_database().map(Value::from),
        );
        insert_some(&mut entry, "modelId", self.model_id().map(Value::from));
        entry.insert("epList".to_string(), json!(ep_list));
        entry.insert("endpoints".to_string(), Value::Object(endpoint_map));
        insert_some(
            &mut entry,
            "appVersion",
            self.application_version().map(Value::from),
        );
        insert_some(
            &mut entry,
            "stackVersion",
            self.stack_version().map(Value::from),
        );
        insert_some(
            &mut entry,
            "hwVersion",
            self.hardware_version().map(Value::from),
        );
        insert_some(&mut entry, "dateCode", self.date_code().map(Value::from));
        insert_some(
            &mut entry,
            "swBuildId",
            self.software_build_id().map(Value::from),
        );
        insert_some(
            &mut entry,
            "zclVersion",
            self.zcl_version().map(Value::from),
        );
        entry.insert(
            "interviewCompleted".to_string(),
            json!(interview_state == InterviewState::Successful),
        );
        entry.insert(
            "interviewState".to_string(),
            json!(if interview_state == InterviewState::InProgress {
                InterviewState::Pending.as_str()
            } else {
                interview_state.as_str()
            }),
        );
        entry.insert("meta".to_string(), self.meta.lock().unwrap().clone());
        insert_some(&mut entry, "lastSeen", self.last_seen().map(Value::from));
        insert_some(
            &mut entry,
            "checkinInterval",
            self.checkin_interval().map(Value::from),
        );
        insert_some(
            &mut entry,
            "gpSecurityKey",
            self.gp_security_key().map(|key| json!(key)),
        );
        Value::Object(entry)
    }

    /// Upstream `get powerSource()` (`device.js:166-168`): code 0 (and an
    /// unknown code) is observable as `undefined`, which `JSON.stringify`
    /// omits. The internal genBasic value keeps the numeric code.
    fn power_source_for_database(&self) -> Option<String> {
        let gen_basic = self.gen_basic.lock().unwrap();
        let code = match gen_basic.get("powerSource")? {
            Value::Number(number) => number.as_u64()? as u8,
            Value::String(name) => crate::zspec::zcl::definition::consts::power_sources()
                .iter()
                .find_map(|(code, candidate)| (*candidate == name).then_some(*code))?,
            _ => return None,
        };
        if code == 0 {
            return None;
        }
        crate::zspec::zcl::definition::consts::power_sources()
            .get(&code)
            .map(|name| (*name).to_string())
    }

    /// Test/embedding hook: the exact database entry this device would write.
    #[doc(hidden)]
    pub fn test_database_entry(&self) -> Value {
        self.to_database_entry()
    }

    pub fn save(&self, write_database: bool) {
        let entry = self.to_database_entry();
        let _ = Entity::database()
            .lock()
            .unwrap()
            .update(entry, write_database);
    }

    fn load_from_database_if_necessary() {
        if !LOADED.swap(true, Ordering::SeqCst) {
            let entries = Entity::database()
                .lock()
                .unwrap()
                .get_entries_iterator(&[
                    EntityType::DeviceType(DeviceType::Coordinator),
                    EntityType::DeviceType(DeviceType::EndDevice),
                    EntityType::DeviceType(DeviceType::Router),
                    EntityType::DeviceType(DeviceType::GreenPower),
                    EntityType::DeviceType(DeviceType::Unknown),
                ])
                .cloned()
                .collect::<Vec<_>>();
            for entry in &entries {
                let device = Device::from_database_entry(entry);
                devices_slot()
                    .write()
                    .unwrap()
                    .insert(device.ieee_addr(), device.clone());
                nwk_slot()
                    .write()
                    .unwrap()
                    .insert(device.network_address(), device.ieee_addr());
            }
        }
    }

    pub fn find(ieee_or_nwk: Value, include_deleted: bool) -> Option<Arc<Device>> {
        match ieee_or_nwk {
            Value::String(ieee) => Self::by_ieee_addr(&ieee, include_deleted),
            Value::Number(number) => {
                Self::by_network_address(number.as_u64().unwrap_or(0) as u16, include_deleted)
            }
            _ => None,
        }
    }

    pub fn by_ieee_addr(ieee_addr: &str, include_deleted: bool) -> Option<Arc<Device>> {
        Self::load_from_database_if_necessary();
        if include_deleted {
            let deleted = deleted_slot().read().unwrap().get(ieee_addr).cloned();
            deleted.or_else(|| devices_slot().read().unwrap().get(ieee_addr).cloned())
        } else {
            devices_slot().read().unwrap().get(ieee_addr).cloned()
        }
    }

    pub fn by_network_address(network_address: u16, include_deleted: bool) -> Option<Arc<Device>> {
        Self::load_from_database_if_necessary();
        let ieee = nwk_slot().read().unwrap().get(&network_address).cloned()?;
        Self::by_ieee_addr(&ieee, include_deleted)
    }

    pub fn by_type(r#type: DeviceType) -> Vec<Arc<Device>> {
        Self::all_iterator(|device| device.r#type() == r#type)
    }

    pub fn is_deleted_by_ieee_addr(ieee_addr: &str) -> bool {
        Self::load_from_database_if_necessary();
        deleted_slot().read().unwrap().contains_key(ieee_addr)
    }

    pub fn is_deleted_by_network_address(network_address: u16) -> bool {
        Self::load_from_database_if_necessary();
        nwk_slot()
            .read()
            .unwrap()
            .get(&network_address)
            .is_some_and(|ieee| deleted_slot().read().unwrap().contains_key(ieee))
    }

    pub fn all() -> Vec<Arc<Device>> {
        Self::load_from_database_if_necessary();
        devices_slot().read().unwrap().values().cloned().collect()
    }

    pub fn all_iterator(predicate: impl Fn(&Arc<Device>) -> bool) -> Vec<Arc<Device>> {
        Self::all()
            .into_iter()
            .filter(|device| predicate(device))
            .collect()
    }

    pub fn undelete(self: &Arc<Self>) -> Result<(), String> {
        if deleted_slot()
            .write()
            .unwrap()
            .remove(&self.ieee_addr())
            .is_some()
        {
            devices_slot()
                .write()
                .unwrap()
                .insert(self.ieee_addr(), self.clone());
            Entity::database()
                .lock()
                .unwrap()
                .insert(self.to_database_entry())
        } else {
            Err(format!("Device '{}' is not deleted", self.ieee_addr()))
        }
    }

    pub fn create(
        r#type: DeviceType,
        ieee_addr: &str,
        network_address: u16,
        manufacturer_id: Option<u16>,
        manufacturer_name: Option<String>,
        power_source: Option<String>,
        model_id: Option<String>,
        interview_state: InterviewState,
        gp_security_key: Option<Vec<u8>>,
    ) -> Result<Arc<Device>, String> {
        Self::load_from_database_if_necessary();
        if devices_slot().read().unwrap().contains_key(ieee_addr) {
            return Err(format!(
                "Device with IEEE address '{ieee_addr}' already exists"
            ));
        }
        let id = Entity::database().lock().unwrap().new_id();
        let device = Arc::new(Self::new(
            id,
            r#type,
            ieee_addr.to_string(),
            network_address,
            manufacturer_id,
            Vec::new(),
            manufacturer_name,
            power_source,
            model_id,
            None,
            None,
            None,
            None,
            None,
            None,
            interview_state,
            json!({}),
            None,
            None,
            0,
            gp_security_key,
        ));
        Entity::database()
            .lock()
            .unwrap()
            .insert(device.to_database_entry())?;
        devices_slot()
            .write()
            .unwrap()
            .insert(device.ieee_addr(), device.clone());
        nwk_slot()
            .write()
            .unwrap()
            .insert(network_address, device.ieee_addr());
        Ok(device)
    }

    /// Upstream `interview(ignoreCache = false)`.
    pub async fn interview(self: &Arc<Self>, ignore_cache: bool) -> Result<(), String> {
        if self.interview_state() == InterviewState::InProgress {
            let message = format!(
                "Interview - interview already in progress for '{}'",
                self.ieee_addr()
            );
            logger().debug(&message, NS);
            return Err(message);
        }
        *self.interview_state.lock().unwrap() = InterviewState::InProgress;
        logger().debug(
            &format!("Interview - start device '{}'", self.ieee_addr()),
            NS,
        );
        let result = self.interview_internal(ignore_cache).await;
        match result {
            Ok(()) => {
                logger().debug(
                    &format!("Interview - completed for device '{}'", self.ieee_addr()),
                    NS,
                );
                *self.interview_state.lock().unwrap() = InterviewState::Successful;
            }
            Err(error) => {
                if self.interview_quirks() {
                    *self.interview_state.lock().unwrap() = InterviewState::Successful;
                    logger().debug(
                        &format!(
                            "Interview - completed for device '{}' because of quirks ('{error}')",
                            self.ieee_addr()
                        ),
                        NS,
                    );
                } else {
                    *self.interview_state.lock().unwrap() = InterviewState::Failed;
                    logger().debug(
                        &format!(
                            "Interview - failed for device '{}' with error '{error}'",
                            self.ieee_addr()
                        ),
                        NS,
                    );
                    self.save(true);
                    return Err(error);
                }
            }
        }
        self.save(true);
        Ok(())
    }

    fn interview_quirks(&self) -> bool {
        logger().debug(
            &format!(
                "Interview - quirks check for '{:?}'-'{:?}'-'{}'",
                self.model_id(),
                self.manufacturer_name(),
                self.r#type().as_str()
            ),
            NS,
        );
        let manufacturer_name = self.manufacturer_name().unwrap_or_default();
        let model_id = self.model_id().unwrap_or_default();

        if manufacturer_name == "HOBEIAN"
            || (matches_ts_model(&model_id)
                && (matches_tz_name(&manufacturer_name)
                    || manufacturer_name.starts_with("_TYZB01_")))
        {
            // Upstream: `this.#genBasic.powerSource = this.#genBasic.powerSource || Zcl.PowerSource.Battery;`
            // so the default Unknown (0) also counts as unset.
            if self
                .gen_basic
                .lock()
                .unwrap()
                .get("powerSource")
                .is_none_or(|value| value.as_u64() == Some(0))
            {
                self.set_power_source(json!("Battery"));
            }
            logger().debug("Interview - quirks matched for Tuya end device", NS);
            return true;
        }

        if self.manufacturer_id() == Some(0xabcd) {
            self.set_manufacturer_name(Some("Control4".to_string()));
            self.set_model_id("C4-Zigbee".to_string());
            self.set_power_source(json!("Mains (single phase)"));
            logger().debug("Interview - quirks matched for Control4 device", NS);
            return true;
        }

        let mut matched: Option<&str> = None;
        for key in [
            "^3R.*?Z",
            "lumi..*",
            "TERNCY-PP01",
            "3RWS18BZ",
            "MULTI-MECI--EA01",
            "MOT003",
            "C-ZB-SEDC",
            "C-ZB-SEMO",
            "CS-T9C-A0-BG",
            "SNZB-01",
            "3011",
            "Smart Siren",
            "^ZHOT[12]01",
        ] {
            if model_matches(&model_id, key) {
                matched = Some(key);
                break;
            }
        }
        let Some(matched) = matched else {
            logger().debug("Interview - quirks did not match", NS);
            return false;
        };
        logger().debug(
            &format!(
                "Interview procedure failed but got modelID matching '{matched}', assuming interview succeeded"
            ),
            NS,
        );
        match matched {
            "^3R.*?Z" => {
                if self.r#type() == DeviceType::Unknown {
                    self.set_type(DeviceType::EndDevice);
                }
                self.set_power_source(json!("Battery"));
            }
            "lumi..*" => {
                if self.r#type() == DeviceType::Unknown {
                    self.set_type(DeviceType::EndDevice);
                }
                if self.manufacturer_id().is_none() {
                    *self.manufacturer_id.lock().unwrap() = Some(4151);
                }
                self.set_manufacturer_name(Some("LUMI".to_string()));
                self.set_power_source(json!("Battery"));
            }
            "TERNCY-PP01" => {
                if self.r#type() == DeviceType::Unknown {
                    self.set_type(DeviceType::EndDevice);
                }
                if self.manufacturer_id().is_none() {
                    *self.manufacturer_id.lock().unwrap() = Some(4648);
                }
                self.set_manufacturer_name(Some("TERNCY".to_string()));
                self.set_power_source(json!("Battery"));
            }
            "3011" => {
                if self.r#type() == DeviceType::Unknown {
                    self.set_type(DeviceType::EndDevice);
                }
                self.set_power_source(json!("Battery"));
            }
            "Smart Siren" => {
                self.set_manufacturer_name(Some("AduroSmart Eria".to_string()));
            }
            _ => {}
        }
        logger().debug(&format!("Interview - quirks matched on '{matched}'"), NS);
        true
    }

    async fn interview_internal(self: &Arc<Self>, ignore_cache: bool) -> Result<(), String> {
        let has_node_descriptor =
            || self.manufacturer_id().is_some() && self.r#type() != DeviceType::Unknown;
        if ignore_cache || !has_node_descriptor() {
            for attempt in 0..6 {
                match self.update_node_descriptor().await {
                    Ok(()) => break,
                    Err(error) => {
                        if self.interview_quirks() {
                            logger().debug(
                                &format!(
                                    "Interview - completed for device '{}' because of quirks ('{error}')",
                                    self.ieee_addr()
                                ),
                                NS,
                            );
                            return Ok(());
                        }
                        logger().debug(
                            &format!(
                                "Interview - node descriptor request failed for '{}', attempt {}",
                                self.ieee_addr(),
                                attempt + 1
                            ),
                            NS,
                        );
                    }
                }
            }
        } else {
            logger().debug(
                &format!(
                    "Interview - skip node descriptor request for '{}', already got it",
                    self.ieee_addr()
                ),
                NS,
            );
        }
        if !has_node_descriptor() {
            return Err(format!(
                "Interview failed because can not get node descriptor ('{}')",
                self.ieee_addr()
            ));
        }

        if self.manufacturer_id() == Some(4619) && self.r#type() == DeviceType::EndDevice {
            logger().debug(
                "Interview - Detected Tuya end device, waiting 10 seconds...",
                NS,
            );
            wait(10000).await;
        } else if matches!(self.manufacturer_id(), Some(0) | Some(4098)) {
            logger().debug(
                "Interview - Detected potential Tuya end device, reading modelID and manufacturerName...",
                NS,
            );
            let endpoint = Endpoint::create(
                1,
                None,
                None,
                Vec::new(),
                Vec::new(),
                self.network_address(),
                &self.ieee_addr(),
            );
            if let Ok(result) = endpoint
                .read(
                    Value::from("genBasic"),
                    json!(["modelId", "manufacturerName"]),
                    Some(crate::controller::model::endpoint::Options {
                        send_policy: Some(crate::controller::tstype::SendPolicy::Immediate),
                        ..Default::default()
                    }),
                )
                .await
            {
                self.update_gen_basic(result);
            } else {
                logger().debug(
                    &format!(
                        "Interview - Tuya read modelID and manufacturerName failed for {}",
                        self.ieee_addr()
                    ),
                    NS,
                );
            }
        }

        let mut got_active_endpoints = false;
        for attempt in 0..2 {
            match self.update_active_endpoints().await {
                Ok(()) => {
                    got_active_endpoints = true;
                    break;
                }
                Err(error) => logger().debug(
                    &format!(
                        "Interview - active endpoints request failed for '{}', attempt {} ({error})",
                        self.ieee_addr(),
                        attempt + 1
                    ),
                    NS,
                ),
            }
        }
        if !got_active_endpoints {
            return Err(format!(
                "Interview failed because can not get active endpoints ('{}')",
                self.ieee_addr()
            ));
        }
        logger().debug(
            &format!(
                "Interview - got active endpoints for device '{}'",
                self.ieee_addr()
            ),
            NS,
        );

        let coordinator = Device::by_type(DeviceType::Coordinator)
            .first()
            .cloned()
            .ok_or_else(|| "Coordinator not found".to_string())?;
        let mut gen_basic_attrs = INTERVIEW_GENBASIC_ATTRIBUTES
            .iter()
            .map(|value| value.to_string())
            .collect::<Vec<_>>();

        for endpoint in self.endpoints() {
            endpoint.update_simple_descriptor().await?;
            logger().debug(
                &format!(
                    "Interview - got simple descriptor for endpoint '{}' device '{}'",
                    endpoint.ID,
                    self.ieee_addr()
                ),
                NS,
            );

            if endpoint.supports_input_cluster(Value::from("genBasic")) {
                for key in gen_basic_attrs.clone() {
                    let cached = self.gen_basic.lock().unwrap().get(&key).cloned();
                    let cached_empty =
                        cached.is_none() || cached == Some(Value::String(String::new()));
                    let cached_power_unknown =
                        key == "powerSource" && self.power_source().as_deref() == Some("Unknown");
                    if !(ignore_cache || cached_empty || cached_power_unknown) {
                        continue;
                    }
                    let read = async {
                        match endpoint
                            .read(
                                Value::from("genBasic"),
                                json!([key]),
                                Some(crate::controller::model::endpoint::Options {
                                    send_policy: Some(
                                        crate::controller::tstype::SendPolicy::Immediate,
                                    ),
                                    ..Default::default()
                                }),
                            )
                            .await
                        {
                            Ok(value) => Ok(value),
                            Err(error) => {
                                if key == "modelId" || key == "manufacturerName" {
                                    logger().debug(
                                        &format!(
                                            "Interview - first {key} retrieval attempt failed, retrying after 10 seconds..."
                                        ),
                                        NS,
                                    );
                                    wait(10000).await;
                                    endpoint
                                        .read(
                                            Value::from("genBasic"),
                                            json!([key]),
                                            Some(crate::controller::model::endpoint::Options {
                                                send_policy: Some(
                                                    crate::controller::tstype::SendPolicy::Immediate,
                                                ),
                                                ..Default::default()
                                            }),
                                        )
                                        .await
                                } else {
                                    Err(error)
                                }
                            }
                        }
                    }
                    .await;
                    match read {
                        Ok(value) => {
                            self.update_gen_basic(value);
                            gen_basic_attrs.retain(|attribute| attribute != &key);
                            logger().debug(
                                &format!(
                                    "Interview - got '{key}' for device '{}'",
                                    self.ieee_addr()
                                ),
                                NS,
                            );
                        }
                        Err(error) => logger().debug(
                            &format!(
                                "Interview - failed to read attribute '{key}' from endpoint '{}' ({error})",
                                endpoint.ID
                            ),
                            NS,
                        ),
                    }
                }
            }

            if endpoint.supports_input_cluster(Value::from("ssIasZone")) {
                logger().debug(
                    &format!(
                        "Interview - IAS - enrolling '{}' endpoint '{}'",
                        self.ieee_addr(),
                        endpoint.ID
                    ),
                    NS,
                );
                let immediate = Some(crate::controller::model::endpoint::Options {
                    send_policy: Some(crate::controller::tstype::SendPolicy::Immediate),
                    ..Default::default()
                });
                let state_before = endpoint
                    .read(
                        Value::from("ssIasZone"),
                        json!(["iasCieAddr", "zoneState"]),
                        immediate.clone(),
                    )
                    .await?;
                logger().debug(
                    &format!("Interview - IAS - before enrolling state: '{state_before}'"),
                    NS,
                );
                if state_before.get("zoneState").and_then(Value::as_u64) != Some(1)
                    || state_before.get("iasCieAddr").and_then(Value::as_str)
                        != Some(coordinator.ieee_addr().as_str())
                {
                    logger().debug("Interview - IAS - not enrolled, enrolling", NS);
                    endpoint
                        .write(
                            Value::from("ssIasZone"),
                            json!({"iasCieAddr": coordinator.ieee_addr()}),
                            immediate.clone(),
                        )
                        .await?;
                    logger().debug("Interview - IAS - wrote iasCieAddr", NS);
                    wait(500).await;
                    logger().debug(
                        &format!(
                            "IAS - '{}' sending enroll response (auto enroll)",
                            self.ieee_addr()
                        ),
                        NS,
                    );
                    endpoint
                        .command(
                            Value::from("ssIasZone"),
                            Value::from("enrollRsp"),
                            json!({"enrollrspcode": 0, "zoneid": 23}),
                            Some(crate::controller::model::endpoint::Options {
                                disable_default_response: Some(true),
                                send_policy: Some(crate::controller::tstype::SendPolicy::Immediate),
                                ..Default::default()
                            }),
                        )
                        .await?;
                    let mut enrolled = false;
                    for attempt in 0..20 {
                        wait(500).await;
                        let state_after = endpoint
                            .read(
                                Value::from("ssIasZone"),
                                json!(["iasCieAddr", "zoneState"]),
                                immediate.clone(),
                            )
                            .await?;
                        logger().debug(
                            &format!(
                                "Interview - IAS - after enrolling state ({attempt}): '{state_after}'"
                            ),
                            NS,
                        );
                        if state_after.get("zoneState").and_then(Value::as_u64) == Some(1) {
                            enrolled = true;
                            break;
                        }
                    }
                    if !enrolled {
                        return Err(format!(
                            "Interview failed because of failed IAS enroll (zoneState didn't change ('{}')",
                            self.ieee_addr()
                        ));
                    }
                } else {
                    logger().debug("Interview - IAS - already enrolled, skipping enroll", NS);
                }
            }
        }

        let poll_endpoints = self
            .endpoints()
            .into_iter()
            .filter(|endpoint| endpoint.supports_input_cluster(Value::from("genPollCtrl")))
            .collect::<Vec<_>>();
        for endpoint in poll_endpoints {
            logger().debug(
                &format!(
                    "Interview - Poll control - binding '{}' endpoint '{}'",
                    self.ieee_addr(),
                    endpoint.ID
                ),
                NS,
            );
            let coordinator_endpoint = coordinator
                .endpoints()
                .first()
                .cloned()
                .ok_or_else(|| "Coordinator has no endpoint".to_string())?;
            if let Err(error) = endpoint
                .bind(
                    Value::from("genPollCtrl"),
                    crate::controller::model::endpoint::BindTarget::Endpoint(coordinator_endpoint),
                )
                .await
            {
                logger().debug(
                    &format!("Interview - failed to bind genPollCtrl ({error})"),
                    NS,
                );
                continue;
            }
            if let Ok(poll_period) = endpoint
                .read(
                    Value::from("genPollCtrl"),
                    json!(["checkinInterval"]),
                    Some(crate::controller::model::endpoint::Options {
                        send_policy: Some(crate::controller::tstype::SendPolicy::Immediate),
                        ..Default::default()
                    }),
                )
                .await
            {
                let interval = poll_period
                    .get("checkinInterval")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    / 4;
                self.set_checkin_interval(Some(interval));
                self.reset_pending_request_timeout();
            }
        }
        Ok(())
    }

    /// Upstream `updateNodeDescriptor()`.
    pub async fn update_node_descriptor(&self) -> Result<(), String> {
        let cluster_id = ClusterId::NODE_DESCRIPTOR_REQUEST;
        let payload = BuffaloZdo::build_request(
            Entity::adapter().has_zdo_message_overhead(),
            cluster_id,
            &[json!(self.network_address())],
        );
        let response = Entity::adapter()
            .send_zdo(
                &self.ieee_addr(),
                self.network_address(),
                cluster_id,
                &payload,
                false,
            )
            .await?;
        if !BuffaloZdo::check_status(&response) {
            return Err(zdo_status_error(&response));
        }
        let node_descriptor = response.get(1).cloned().unwrap_or(Value::Null);
        *self.manufacturer_id.lock().unwrap() = node_descriptor
            .get("manufacturerCode")
            .and_then(Value::as_u64)
            .map(|value| value as u16);
        match node_descriptor.get("logicalType").and_then(Value::as_u64) {
            Some(0) => self.set_type(DeviceType::Coordinator),
            Some(1) => self.set_type(DeviceType::Router),
            Some(2) => self.set_type(DeviceType::EndDevice),
            _ => {}
        }
        logger().debug(
            &format!(
                "Interview - got node descriptor for device '{}'",
                self.ieee_addr()
            ),
            NS,
        );
        let revision = node_descriptor
            .get("serverMask")
            .and_then(|mask| mask.get("stackComplianceRevision"))
            .and_then(Value::as_u64)
            .unwrap_or(0) as u16;
        if revision < ZIGBEE_REVISION - 1 {
            let rev = if revision < 21 {
                "pre-21".to_string()
            } else {
                revision.to_string()
            };
            logger().info(
                &format!(
                    "Device '{}' is only compliant to revision '{rev}' of the Zigbee specification (current revision: {ZIGBEE_REVISION}).",
                    self.ieee_addr()
                ),
                NS,
            );
        }
        Ok(())
    }

    /// Upstream `updateActiveEndpoints()`.
    pub async fn update_active_endpoints(&self) -> Result<(), String> {
        let cluster_id = ClusterId::ACTIVE_ENDPOINTS_REQUEST;
        let payload = BuffaloZdo::build_request(
            Entity::adapter().has_zdo_message_overhead(),
            cluster_id,
            &[json!(self.network_address())],
        );
        let response = Entity::adapter()
            .send_zdo(
                &self.ieee_addr(),
                self.network_address(),
                cluster_id,
                &payload,
                false,
            )
            .await?;
        if !BuffaloZdo::check_status(&response) {
            return Err(zdo_status_error(&response));
        }
        let mut active = response
            .get(1)
            .and_then(|value| value.get("endpointList"))
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_u64)
                    .map(|v| v as u8)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        active.sort_unstable();
        for endpoint_id in &active {
            if *endpoint_id != 0 && self.get_endpoint(*endpoint_id).is_none() {
                self.endpoints.lock().unwrap().push(Endpoint::create(
                    *endpoint_id,
                    None,
                    None,
                    Vec::new(),
                    Vec::new(),
                    self.network_address(),
                    &self.ieee_addr(),
                ));
            }
        }
        self.endpoints
            .lock()
            .unwrap()
            .retain(|endpoint| active.contains(&endpoint.ID));
        Ok(())
    }

    /// Upstream `requestNetworkAddress()`.
    pub async fn request_network_address(&self) -> Result<(), String> {
        let cluster_id = ClusterId::NETWORK_ADDRESS_REQUEST;
        let payload = BuffaloZdo::build_request(
            Entity::adapter().has_zdo_message_overhead(),
            cluster_id,
            &[json!(self.ieee_addr()), json!(false), json!(0)],
        );
        Entity::adapter()
            .send_zdo(
                &self.ieee_addr(),
                BroadcastAddress::RX_ON_WHEN_IDLE as u16,
                cluster_id,
                &payload,
                true,
            )
            .await?;
        Ok(())
    }

    /// Upstream `removeFromNetwork(clearCache = false)`.
    pub async fn remove_from_network(self: &Arc<Self>, clear_cache: bool) -> Result<(), String> {
        if self.r#type() == DeviceType::GreenPower {
            let payload = json!({
                "options": 0x002550,
                "srcID": self.ieee_addr().trim_start_matches("0x").parse::<u64>().unwrap_or(0),
            });
            let cluster = Utils::get_cluster(33u32, None, &self.custom_clusters());
            let command = Utils::get_cluster_command_response(&cluster, "pairing");
            let frame = Frame::create_with_definitions(
                cluster,
                command,
                FrameType::SPECIFIC as u8,
                Direction::SERVER_TO_CLIENT as u8,
                true,
                None,
                zcl_transaction_sequence_number::next(),
                payload,
                0,
            );
            Entity::adapter()
                .send_zcl_frame_to_all(
                    242,
                    &frame,
                    242,
                    BroadcastAddress::RX_ON_WHEN_IDLE as u16,
                    None,
                )
                .await?;
        } else {
            let cluster_id = ClusterId::LEAVE_REQUEST;
            let payload = BuffaloZdo::build_request(
                Entity::adapter().has_zdo_message_overhead(),
                cluster_id,
                &[json!(self.ieee_addr()), json!(WITHOUT_REJOIN)],
            );
            let response = Entity::adapter()
                .send_zdo(
                    &self.ieee_addr(),
                    self.network_address(),
                    cluster_id,
                    &payload,
                    false,
                )
                .await?;
            if !BuffaloZdo::check_status(&response) {
                return Err(zdo_status_error(&response));
            }
        }
        self.remove_from_database(clear_cache);
        Ok(())
    }

    /// Upstream `removeFromDatabase(clearCache = false)`.
    pub fn remove_from_database(self: &Arc<Self>, clear_cache: bool) {
        Self::load_from_database_if_necessary();
        for endpoint in self.endpoints() {
            endpoint.remove_from_all_groups_database();
        }
        {
            let database_arc = Entity::database();
            let mut database = database_arc.lock().unwrap();
            if database.has(self.id) {
                let _ = database.remove(self.id);
            }
        }
        if clear_cache {
            devices_slot().write().unwrap().remove(&self.ieee_addr());
        } else {
            deleted_slot()
                .write()
                .unwrap()
                .insert(self.ieee_addr(), self.clone());
            devices_slot().write().unwrap().remove(&self.ieee_addr());
            if self.r#type() != DeviceType::GreenPower {
                *self.interview_state.lock().unwrap() = InterviewState::Pending;
            }
            *self.meta.lock().unwrap() = json!({});
            let mut new_endpoints = Vec::new();
            for endpoint in self.endpoints() {
                new_endpoints.push(Endpoint::create(
                    endpoint.ID,
                    *endpoint.profile_id.lock().unwrap(),
                    *endpoint.device_id.lock().unwrap(),
                    endpoint.input_clusters.lock().unwrap().clone(),
                    endpoint.output_clusters.lock().unwrap().clone(),
                    self.network_address(),
                    &self.ieee_addr(),
                ));
            }
            *self.endpoints.lock().unwrap() = new_endpoints;
        }
    }

    /// Upstream `lqi()`.
    pub async fn lqi(&self) -> Result<Vec<Value>, String> {
        let cluster_id = ClusterId::LQI_TABLE_REQUEST;
        let mut table = Vec::new();
        let mut request = |start_index: u16| {
            let ieee = self.ieee_addr();
            let network = self.network_address();
            async move {
                let payload = BuffaloZdo::build_request(
                    Entity::adapter().has_zdo_message_overhead(),
                    cluster_id,
                    &[json!(start_index)],
                );
                let response = Entity::adapter()
                    .send_zdo(&ieee, network, cluster_id, &payload, false)
                    .await?;
                if !BuffaloZdo::check_status(&response) {
                    return Err(zdo_status_error(&response));
                }
                let result = response.get(1).cloned().unwrap_or(Value::Null);
                let entries = result
                    .get("entryList")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let total = result
                    .get("neighborTableEntries")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize;
                Ok::<(usize, Vec<Value>), String>((total, entries))
            }
        };
        let (size, entries) = request(0).await?;
        table.extend(entries);
        let mut next_start = table.len() as u16;
        while table.len() < size {
            let (_, entries) = request(next_start).await?;
            next_start += entries.len() as u16;
            table.extend(entries);
        }
        Ok(table)
    }

    /// Upstream `routingTable()`.
    pub async fn routing_table(&self) -> Result<Vec<Value>, String> {
        let cluster_id = ClusterId::ROUTING_TABLE_REQUEST;
        let mut table = Vec::new();
        let mut request = |start_index: u16| {
            let ieee = self.ieee_addr();
            let network = self.network_address();
            async move {
                let payload = BuffaloZdo::build_request(
                    Entity::adapter().has_zdo_message_overhead(),
                    cluster_id,
                    &[json!(start_index)],
                );
                let response = Entity::adapter()
                    .send_zdo(&ieee, network, cluster_id, &payload, false)
                    .await?;
                if !BuffaloZdo::check_status(&response) {
                    return Err(zdo_status_error(&response));
                }
                let result = response.get(1).cloned().unwrap_or(Value::Null);
                let entries = result
                    .get("entryList")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let total = result
                    .get("routingTableEntries")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize;
                Ok::<(usize, Vec<Value>), String>((total, entries))
            }
        };
        let (size, entries) = request(0).await?;
        table.extend(entries);
        let mut next_start = table.len() as u16;
        while table.len() < size {
            let (_, entries) = request(next_start).await?;
            next_start += entries.len() as u16;
            table.extend(entries);
        }
        Ok(table)
    }

    /// Upstream `bindingTable()`.
    pub async fn binding_table(&self) -> Result<Vec<Value>, String> {
        let cluster_id = ClusterId::BINDING_TABLE_REQUEST;
        let mut table = Vec::new();
        let mut request = |start_index: u16| {
            let ieee = self.ieee_addr();
            let network = self.network_address();
            async move {
                let payload = BuffaloZdo::build_request(
                    Entity::adapter().has_zdo_message_overhead(),
                    cluster_id,
                    &[json!(start_index)],
                );
                let response = Entity::adapter()
                    .send_zdo(&ieee, network, cluster_id, &payload, false)
                    .await?;
                if !BuffaloZdo::check_status(&response) {
                    return Err(zdo_status_error(&response));
                }
                let result = response.get(1).cloned().unwrap_or(Value::Null);
                let entries = result
                    .get("entryList")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let total = result
                    .get("bindingTableEntries")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize;
                Ok::<(usize, Vec<Value>), String>((total, entries))
            }
        };
        let (size, entries) = request(0).await?;
        table.extend(entries);
        let mut next_start = table.len() as u16;
        while table.len() < size {
            let (_, entries) = request(next_start).await?;
            next_start += entries.len() as u16;
            table.extend(entries);
        }
        for endpoint in self.endpoints() {
            let mut new_binds = Vec::new();
            for entry in &table {
                if entry.get("sourceEui64").and_then(Value::as_str)
                    != Some(self.ieee_addr().as_str())
                    || entry.get("sourceEndpoint").and_then(Value::as_u64)
                        != Some(endpoint.ID as u64)
                {
                    continue;
                }
                let cluster = entry.get("clusterId").and_then(Value::as_u64).unwrap_or(0) as u16;
                if entry.get("destAddrMode").and_then(Value::as_u64) == Some(1) {
                    new_binds.push(BindInternal {
                        cluster,
                        r#type: "group".to_string(),
                        device_ieee_address: None,
                        endpoint_id: None,
                        group_id: entry.get("dest").and_then(Value::as_u64).map(|v| v as u16),
                    });
                } else {
                    new_binds.push(BindInternal {
                        cluster,
                        r#type: "endpoint".to_string(),
                        device_ieee_address: entry
                            .get("dest")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        endpoint_id: entry
                            .get("destEndpoint")
                            .and_then(Value::as_u64)
                            .map(|v| v as u8),
                        group_id: None,
                    });
                }
            }
            endpoint.save_bindings(new_binds);
        }
        Ok(table)
    }

    /// Upstream `clearAllBindings(eui64List)`.
    pub async fn clear_all_bindings(&self, eui64_list: Vec<String>) -> Result<(), String> {
        let cluster_id = ClusterId::CLEAR_ALL_BINDINGS_REQUEST;
        let payload = BuffaloZdo::build_request(
            Entity::adapter().has_zdo_message_overhead(),
            cluster_id,
            &[json!({"eui64List": eui64_list})],
        );
        let response = Entity::adapter()
            .send_zdo(
                &self.ieee_addr(),
                self.network_address(),
                cluster_id,
                &payload,
                false,
            )
            .await?;
        if !BuffaloZdo::check_status(&response) {
            return Err(zdo_status_error(&response));
        }
        if (eui64_list.len() == 1
            && eui64_list[0].to_lowercase() == crate::zspec::consts::BLANK_EUI64)
            || eui64_list
                .iter()
                .any(|eui| eui.to_lowercase() == self.ieee_addr())
        {
            for endpoint in self.endpoints() {
                endpoint.clear_bindings();
            }
        }
        Ok(())
    }

    /// Upstream `ping(disableRecovery = true)`.
    pub async fn ping(&self, disable_recovery: bool) -> Result<(), String> {
        let endpoints = self.endpoints();
        let endpoint = endpoints
            .iter()
            .find(|endpoint| {
                endpoint
                    .input_clusters
                    .lock()
                    .unwrap()
                    .contains(&GEN_BASIC_CLUSTER_ID)
            })
            .or_else(|| endpoints.first())
            .ok_or_else(|| "Device has no endpoints".to_string())?;
        endpoint
            .read(
                Value::from("genBasic"),
                json!(["zclVersion"]),
                Some(crate::controller::model::endpoint::Options {
                    disable_recovery: Some(disable_recovery),
                    send_policy: Some(crate::controller::tstype::SendPolicy::Immediate),
                    ..Default::default()
                }),
            )
            .await?;
        Ok(())
    }

    /// Upstream `addCustomCluster(name, cluster)`.
    pub fn add_custom_cluster(&self, name: &str, cluster: Cluster) -> Result<(), String> {
        if cluster.ID == 0x1000 || cluster.ID == 0x0021 {
            return Err(
                "Overriding of greenPower or touchlink cluster is not supported".to_string(),
            );
        }
        let mut custom_clusters = self.custom_clusters.lock().unwrap();
        if Utils::is_cluster_name(name) {
            let existing = custom_clusters
                .get(name)
                .cloned()
                .unwrap_or_else(|| Utils::get_cluster(name, None, &CustomClusters::empty()));
            if existing.ID != cluster.ID {
                return Err(format!(
                    "Custom cluster ID ({}) should match existing cluster ID ({})",
                    cluster.ID, existing.ID
                ));
            }
            let mut extended = existing;
            extended.name = cluster.name.clone();
            extended.ID = cluster.ID;
            extended.manufacturerCode = cluster.manufacturerCode;
            // Custom definitions extend the catalog: give every merged member a
            // higher definition order so "last inserted wins" lookups (upstream
            // object overwrite semantics) stay deterministic.
            let mut next_order = extended
                .attributes
                .values()
                .map(|attribute| attribute.order)
                .max()
                .unwrap_or(0)
                + 1;
            for (key, mut value) in cluster.attributes.clone() {
                value.order = next_order;
                next_order += 1;
                extended.attributes.insert(key, value);
            }
            let mut next_order = extended
                .commands
                .values()
                .map(|command| command.order)
                .max()
                .unwrap_or(0)
                + 1;
            for (key, mut value) in cluster.commands.clone() {
                value.order = next_order;
                next_order += 1;
                extended.commands.insert(key, value);
            }
            let mut next_order = extended
                .commandsResponse
                .values()
                .map(|command| command.order)
                .max()
                .unwrap_or(0)
                + 1;
            for (key, mut value) in cluster.commandsResponse.clone() {
                value.order = next_order;
                next_order += 1;
                extended.commandsResponse.insert(key, value);
            }
            custom_clusters.insert(extended);
        } else {
            custom_clusters.insert(cluster);
        }
        Ok(())
    }

    /// Upstream `endpoints.find((e) => e.supportsOutputCluster("genOta"))`.
    pub fn ota_endpoint(&self) -> Option<Arc<Endpoint>> {
        self.endpoints()
            .into_iter()
            .find(|endpoint| endpoint.supports_output_cluster(Value::from("genOta")))
    }

    pub fn ota_in_progress(&self) -> bool {
        self.ota_in_progress.load(Ordering::SeqCst)
    }

    pub fn scheduled_ota(&self) -> Option<OtaSource> {
        self.scheduled_ota.lock().unwrap().clone()
    }

    /// Upstream `scheduleOta(source)` (`device.ts:1878-1892`).
    pub fn schedule_ota(&self, source: OtaSource) -> Result<(), String> {
        if self.ota_endpoint().is_none() {
            return Err(format!(
                "No endpoint found with OTA cluster support for {}",
                self.ieee_addr()
            ));
        }
        if self.scheduled_ota.lock().unwrap().is_some() {
            logger().info(
                &format!(
                    "Previously scheduled OTA update for '{}' was cancelled in favor of new schedule request",
                    self.ieee_addr()
                ),
                NS,
            );
        }
        *self.scheduled_ota.lock().unwrap() = Some(source);
        logger().info(
            &format!(
                "Scheduled OTA update for '{}' on next request from device",
                self.ieee_addr()
            ),
            NS,
        );
        Ok(())
    }

    /// Upstream `unscheduleOta()` (`device.ts:1893-1899`).
    pub fn unschedule_ota(&self) {
        if self.scheduled_ota.lock().unwrap().take().is_some() {
            logger().info(
                &format!(
                    "Previously scheduled OTA update for '{}' was cancelled",
                    self.ieee_addr()
                ),
                NS,
            );
        }
    }

    /// Upstream `abortOta()` (`device.ts:1874-1876`): the next block response
    /// carries `ABORT`.
    pub fn abort_ota(&self) -> bool {
        let guard = self.ota_abort.lock().unwrap();
        if let Some(abort) = guard.as_ref() {
            abort.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
    }

    /// Upstream `findMatchingOtaImage` (`device.ts:1530-1580`).
    pub fn find_matching_ota_image<'a>(
        &self,
        images: &'a [OtaImageMeta],
        current: &OtaCurrentImage,
        extra_metas: &OtaExtraMetas,
    ) -> Option<&'a OtaImageMeta> {
        let model_id = self.model_id();
        let manufacturer_name = self.manufacturer_name();
        ota::find_matching_image(
            images,
            current,
            extra_metas,
            model_id.as_deref(),
            manufacturer_name.as_deref(),
        )
    }

    /// Upstream `#waitForOtaCommand` (`device.ts:1495-1519`).
    async fn wait_for_ota_command(
        &self,
        endpoint: &Endpoint,
        command_id: u8,
        default_rsp_command_id: Option<u8>,
        timeout: u64,
    ) -> Result<
        (
            u64,
            tokio::sync::oneshot::Receiver<Result<ZclPayload, String>>,
        ),
        String,
    > {
        Entity::adapter()
            .wait_for_zcl(
                self.network_address(),
                endpoint.ID,
                ota::GEN_OTA_CLUSTER_ID,
                command_id,
                default_rsp_command_id,
                timeout,
            )
            .await
    }

    /// Upstream `#notifyOta` (`device.ts:1582-1602`). Sends `imageNotify` and
    /// waits for `queryNextImageRequest` (60 s).
    pub async fn notify_ota(&self, endpoint: &Arc<Endpoint>) -> Result<(Value, u8), String> {
        let custom_clusters = self.custom_clusters();
        let (waiter_id, receiver) = self
            .wait_for_ota_command(
                endpoint,
                ota::QUERY_NEXT_IMAGE_REQUEST_ID,
                Some(ota::IMAGE_NOTIFY_ID),
                60_000,
            )
            .await?;
        let notify = endpoint
            .command_response(
                Value::from("genOta"),
                Value::from("imageNotify"),
                json!({"payloadType": 0, "queryJitter": 100}),
                Some(Options {
                    send_policy: Some(SendPolicy::Immediate),
                    ..Default::default()
                }),
                None,
            )
            .await;
        if let Err(error) = notify {
            let _ = Entity::adapter().cancel_wait(waiter_id).await;
            return Err(format!("Device didn't respond to OTA request ({error})"));
        }
        match receiver.await {
            Ok(Ok(payload)) => {
                let frame = try_from_buffer(
                    payload.cluster_id,
                    payload.header,
                    &payload.data,
                    &custom_clusters,
                )
                .map_err(|error| format!("Device didn't respond to OTA request ({error})"))?;
                Ok((
                    frame.payload.clone(),
                    frame.header.transaction_sequence_number,
                ))
            }
            Ok(Err(error)) => Err(format!("Device didn't respond to OTA request ({error})")),
            Err(error) => Err(format!("Device didn't respond to OTA request ({error})")),
        }
    }

    /// Upstream `checkOta` (`device.ts:1592-1654`). The index is fetched by
    /// the caller; when `current` is absent this notifies the device and
    /// answers `NO_IMAGE_AVAILABLE` exactly like upstream.
    pub async fn check_ota(
        &self,
        images: &[OtaImageMeta],
        current: Option<Value>,
        extra_metas: &OtaExtraMetas,
        downgrade: bool,
        endpoint: Option<Arc<Endpoint>>,
    ) -> Result<OtaCheckResult, String> {
        let endpoint = endpoint.or_else(|| self.ota_endpoint()).ok_or_else(|| {
            format!(
                "No endpoint found with OTA cluster support for {}",
                self.ieee_addr()
            )
        })?;

        if self.model_id().as_deref() == Some("PP-WHT-US") {
            // https://github.com/Koenkk/zigbee-OTA/pull/14
            if let Some(scenes_endpoint) = self
                .endpoints()
                .into_iter()
                .find(|endpoint| endpoint.supports_output_cluster(Value::from("genScenes")))
            {
                scenes_endpoint
                    .write(
                        Value::from("genScenes"),
                        json!({"currentGroup": 49502}),
                        None,
                    )
                    .await?;
            }
        }

        let mut current = match current {
            Some(current) => current,
            None => {
                let (payload, tsn) = self.notify_ota(&endpoint).await?;
                endpoint
                    .command_response(
                        Value::from("genOta"),
                        Value::from("queryNextImageResponse"),
                        json!({"status": ota::STATUS_NO_IMAGE_AVAILABLE}),
                        None,
                        Some(tsn),
                    )
                    .await?;
                payload
            }
        };

        // Some Lumi devices report a wrong fileVersion in the query; prefer the
        // attribute report value (`device.ts:1618-1627`).
        if let Some(lumi) = self
            .meta
            .lock()
            .unwrap()
            .get("lumiFileVersion")
            .and_then(Value::as_u64)
        {
            if matches!(
                self.model_id().as_deref(),
                Some("lumi.airrtc.agl001")
                    | Some("lumi.curtain.acn003")
                    | Some("lumi.curtain.agl001")
            ) {
                current["fileVersion"] = json!(lumi);
            }
        }

        let current = OtaCurrentImage::from_payload(&current)?;
        let meta = self
            .find_matching_ota_image(images, &current, extra_metas)
            .cloned();
        let available = ota::image_available(meta.as_ref(), &current, downgrade);
        Ok(OtaCheckResult {
            available,
            current,
            available_meta: meta,
        })
    }

    /// Upstream `updateOta` (`device.ts:1656-1872`). The caller has already
    /// notified the device (when needed) and fetched the image. `None` means
    /// no matching/newer image and produces `NO_IMAGE_AVAILABLE`.
    #[allow(clippy::too_many_arguments)]
    pub async fn update_ota(
        &self,
        image: Option<OtaImage>,
        request_payload: &Value,
        request_tsn: u8,
        data_settings: OtaDataSettings,
        abort: Arc<AtomicBool>,
        on_progress: Arc<dyn Fn(u32, u64) + Send + Sync>,
        endpoint: Option<Arc<Endpoint>>,
    ) -> Result<(OtaCurrentImage, Option<OtaCurrentImage>), String> {
        if self.ota_in_progress.swap(true, Ordering::SeqCst) {
            return Err(format!("OTA already in progress for {}", self.ieee_addr()));
        }
        *self.ota_abort.lock().unwrap() = Some(abort.clone());
        let result = self
            .update_ota_inner(
                image,
                request_payload,
                request_tsn,
                data_settings,
                abort,
                on_progress,
                endpoint,
            )
            .await;
        self.ota_in_progress.store(false, Ordering::SeqCst);
        *self.ota_abort.lock().unwrap() = None;
        result
    }

    #[allow(clippy::too_many_arguments)]
    async fn update_ota_inner(
        &self,
        image: Option<OtaImage>,
        request_payload: &Value,
        request_tsn: u8,
        data_settings: OtaDataSettings,
        abort: Arc<AtomicBool>,
        on_progress: Arc<dyn Fn(u32, u64) + Send + Sync>,
        endpoint: Option<Arc<Endpoint>>,
    ) -> Result<(OtaCurrentImage, Option<OtaCurrentImage>), String> {
        let endpoint = endpoint.or_else(|| self.ota_endpoint()).ok_or_else(|| {
            format!(
                "No endpoint found with OTA cluster support for {}",
                self.ieee_addr()
            )
        })?;
        let from = OtaCurrentImage::from_payload(request_payload)?;

        let response = match &image {
            Some(image) => json!({
                "status": ota::STATUS_SUCCESS,
                "manufacturerCode": image.header.manufacturer_code,
                "imageType": image.header.image_type,
                "fileVersion": image.header.file_version,
                "imageSize": image.header.total_image_size,
            }),
            None => json!({"status": ota::STATUS_NO_IMAGE_AVAILABLE}),
        };
        endpoint
            .command_response(
                Value::from("genOta"),
                Value::from("queryNextImageResponse"),
                response,
                None,
                Some(request_tsn),
            )
            .await?;

        let Some(image) = image else {
            return Ok((from, None));
        };

        logger().debug(&format!("Starting OTA update for {}", self.ieee_addr()), NS);
        let to = OtaCurrentImage {
            manufacturer_code: image.header.manufacturer_code,
            image_type: image.header.image_type,
            file_version: image.header.file_version,
            hardware_version: image.header.minimum_hardware_version,
        };
        let session = OtaSession::new(
            self.ieee_addr(),
            self.network_address(),
            endpoint.clone(),
            image,
            data_settings,
            on_progress,
            self.custom_clusters(),
        );
        let end = session.run(abort).await?;
        let end_frame = end;
        let status = end_frame
            .payload
            .get("status")
            .and_then(Value::as_u64)
            .unwrap_or(ota::STATUS_SUCCESS as u64) as u8;

        if status == ota::STATUS_SUCCESS {
            endpoint
                .command_response(
                    Value::from("genOta"),
                    Value::from("upgradeEndResponse"),
                    json!({
                        "manufacturerCode": to.manufacturer_code,
                        "imageType": to.image_type,
                        "fileVersion": to.file_version,
                        // 0 makes the device treat upgradeTime as an offset.
                        "currentTime": 0,
                        "upgradeTime": 1,
                    }),
                    None,
                    Some(end_frame.header.transaction_sequence_number),
                )
                .await?;
            session.progress(100, 0);
            logger().info(
                &format!(
                    "Update of {} successful ({} seconds). Waiting for device announce...",
                    self.ieee_addr(),
                    session.start_time.elapsed().as_secs()
                ),
                NS,
            );
            Ok((from, Some(to)))
        } else {
            // Per the OTA spec a failed upgrade gets a default response, not
            // an upgrade end response (`device.ts:1840-1857`).
            let _ = endpoint
                .default_response(
                    ota::UPGRADE_END_REQUEST_ID,
                    ota::STATUS_SUCCESS,
                    ota::GEN_OTA_CLUSTER_ID,
                    end_frame.header.transaction_sequence_number,
                    None,
                )
                .await;
            Err(format!(
                "OTA update of {} failed with reason: {}",
                self.ieee_addr(),
                status_name(status)
            ))
        }
    }

    fn arc_self(self: &Arc<Self>) -> Arc<Self> {
        self.clone()
    }
}

fn status_name(status: u8) -> String {
    match status {
        0x00 => "SUCCESS".to_owned(),
        0x95 => "ABORT".to_owned(),
        0x96 => "INVALID_IMAGE".to_owned(),
        0x97 => "WAIT_FOR_DATA".to_owned(),
        0x98 => "NO_IMAGE_AVAILABLE".to_owned(),
        0x99 => "REQUIRE_MORE_IMAGE".to_owned(),
        other => format!("0x{other:02x}"),
    }
}

/// Ported from upstream `OtaSession` (`ota.ts:416-630`).
struct OtaSession {
    ieee_addr: String,
    network_address: u16,
    endpoint: Arc<Endpoint>,
    image: OtaImage,
    data_settings: OtaDataSettings,
    on_progress: Arc<dyn Fn(u32, u64) + Send + Sync>,
    custom_clusters: CustomClusters,
    start_time: std::time::Instant,
    last_block_response: Mutex<Option<std::time::Instant>>,
    last_progress_update: Mutex<Option<std::time::Instant>>,
}

impl OtaSession {
    fn new(
        ieee_addr: String,
        network_address: u16,
        endpoint: Arc<Endpoint>,
        image: OtaImage,
        mut data_settings: OtaDataSettings,
        on_progress: Arc<dyn Fn(u32, u64) + Send + Sync>,
        custom_clusters: CustomClusters,
    ) -> Self {
        // Upstream manufacturer-specific request timeout overrides
        // (`ota.ts:432-459`).
        match image.header.manufacturer_code {
            ota::MANUFACTURER_ROBERT_BOSCH_GMBH => data_settings.request_timeout = 60 * 60 * 1000,
            ota::MANUFACTURER_LEGRAND_GROUP => data_settings.request_timeout = 30 * 60 * 1000,
            ota::MANUFACTURER_SHENZHEN_COOLKIT if image.header.image_type == 8199 => {
                data_settings.request_timeout = 3_600_000
            }
            _ => {}
        }
        if data_settings.request_timeout == 0 {
            data_settings.request_timeout = 150_000;
        }
        if data_settings.base_size == 0 {
            data_settings.base_size = 50;
        }

        let expected_blocks =
            (image.header.total_image_size as u64).div_ceil(data_settings.base_size.max(1));
        let blocks_per_sec = if data_settings.response_delay > 0 {
            ((1000.0 / data_settings.response_delay as f64) * 100.0).round() / 100.0
        } else {
            20.0
        };
        let remaining = (expected_blocks as f64 / blocks_per_sec).round() as u64;
        on_progress(0, remaining);
        logger().info(
            &format!(
                "OTA update of '{}' estimated at {} seconds ({} chunks, {} per second)",
                ieee_addr, remaining, expected_blocks, blocks_per_sec
            ),
            NS,
        );

        Self {
            ieee_addr,
            network_address,
            endpoint,
            image,
            data_settings,
            on_progress,
            custom_clusters,
            start_time: std::time::Instant::now(),
            last_block_response: Mutex::new(None),
            last_progress_update: Mutex::new(Some(std::time::Instant::now())),
        }
    }

    fn progress(&self, progress: u32, remaining: u64) {
        (self.on_progress)(progress, remaining);
    }

    async fn register(
        &self,
        command_id: u8,
        default_rsp_command_id: Option<u8>,
        timeout: u64,
    ) -> Result<
        (
            u64,
            tokio::sync::oneshot::Receiver<Result<ZclPayload, String>>,
        ),
        String,
    > {
        Entity::adapter()
            .wait_for_zcl(
                self.network_address,
                self.endpoint.ID,
                ota::GEN_OTA_CLUSTER_ID,
                command_id,
                default_rsp_command_id,
                timeout,
            )
            .await
    }

    fn parse(&self, payload: &ZclPayload) -> Result<Frame, String> {
        try_from_buffer(
            payload.cluster_id,
            payload.header,
            &payload.data,
            &self.custom_clusters,
        )
        .map_err(|error| error.to_string())
    }

    /// Upstream `run` (`ota.ts:475-520`).
    async fn run(&self, abort: Arc<AtomicBool>) -> Result<Frame, String> {
        let mut upgrade = self
            .register(ota::UPGRADE_END_REQUEST_ID, None, 2_147_483_647)
            .await?;

        loop {
            let (block_id, mut block_rx) = self
                .register(
                    ota::IMAGE_BLOCK_REQUEST_ID,
                    Some(ota::IMAGE_BLOCK_RESPONSE_ID),
                    self.data_settings.request_timeout,
                )
                .await?;
            let (page_id, mut page_rx) = self
                .register(
                    ota::IMAGE_PAGE_REQUEST_ID,
                    Some(ota::IMAGE_BLOCK_RESPONSE_ID),
                    self.data_settings.request_timeout,
                )
                .await?;

            let chosen = tokio::select! {
                result = &mut block_rx => (0u8, result),
                result = &mut page_rx => (1u8, result),
                result = &mut upgrade.1 => (2u8, result),
            };

            let _ = Entity::adapter().cancel_wait(block_id).await;
            let _ = Entity::adapter().cancel_wait(page_id).await;

            let (kind, result) = chosen;
            let payload = match result {
                Ok(Ok(payload)) => payload,
                Ok(Err(error)) => {
                    if kind == 2 {
                        return Err(format!(
                            "Device {} did not start/finish firmware download after being notified. ({error})",
                            self.ieee_addr
                        ));
                    }
                    return Err(format!(
                        "Device {} did not start/finish firmware download after being notified. ({error})",
                        self.ieee_addr
                    ));
                }
                Err(error) => {
                    return Err(format!(
                        "Device {} did not start/finish firmware download after being notified. ({error})",
                        self.ieee_addr
                    ));
                }
            };
            let frame = self.parse(&payload)?;

            if frame.header.is_global() {
                // Ignore default responses; re-arm the upgrade waiter when it
                // was the one consumed (this port's matcher cannot exclude
                // global frames by default-response command id).
                if kind == 2 {
                    upgrade = self
                        .register(ota::UPGRADE_END_REQUEST_ID, None, 2_147_483_647)
                        .await?;
                }
                continue;
            }

            match kind {
                2 => {
                    let _ = Entity::adapter().cancel_wait(upgrade.0).await;
                    return Ok(frame);
                }
                1 => {
                    let page_payload = &frame.payload;
                    let page_size = page_payload
                        .get("pageSize")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    let mut page_offset = 0;
                    while page_offset < page_size {
                        let next = self
                            .send_image_block_response(&frame, page_offset, page_size, &abort)
                            .await?;
                        if next <= page_offset {
                            return Err(
                                "OTA page request made no progress (empty block)".to_owned()
                            );
                        }
                        page_offset = next;
                    }
                }
                _ => {
                    self.send_image_block_response(&frame, 0, 0, &abort).await?;
                }
            }
        }
    }

    /// Upstream `sendImageBlockResponse` (`ota.ts:560-625`).
    async fn send_image_block_response(
        &self,
        frame: &Frame,
        page_offset: u64,
        page_size: u64,
        abort: &AtomicBool,
    ) -> Result<u64, String> {
        let delay = self.data_settings.response_delay;
        if delay > 0 {
            let elapsed = self
                .last_block_response
                .lock()
                .unwrap()
                .map(|last| last.elapsed().as_millis() as u64);
            if let Some(elapsed) = elapsed {
                if elapsed < delay {
                    tokio::time::sleep(std::time::Duration::from_millis(delay - elapsed)).await;
                }
            }
        }
        *self.last_block_response.lock().unwrap() = Some(std::time::Instant::now());

        let tsn = frame.header.transaction_sequence_number;
        if abort.load(Ordering::SeqCst) {
            let _ = self
                .endpoint
                .command_response(
                    Value::from("genOta"),
                    Value::from("imageBlockResponse"),
                    json!({"status": ota::STATUS_ABORT}),
                    None,
                    Some(tsn),
                )
                .await;
            return Err("abort".to_owned());
        }

        let block = ota::build_image_block_payload(
            &self.image,
            &frame.payload,
            page_offset,
            page_size,
            self.data_settings.base_size,
        )?;
        let next_offset = page_offset + block.data_size as u64;
        self.endpoint
            .command_response(
                Value::from("genOta"),
                Value::from("imageBlockResponse"),
                block.to_json(),
                None,
                Some(tsn),
            )
            .await?;

        self.maybe_report_progress(&frame.payload);
        Ok(next_offset)
    }

    fn maybe_report_progress(&self, request_payload: &Value) {
        let now = std::time::Instant::now();
        let mut last = self.last_progress_update.lock().unwrap();
        if last.is_some_and(|last| now.duration_since(last) < std::time::Duration::from_secs(30)) {
            return;
        }
        *last = Some(now);
        drop(last);

        let fil_offset = request_payload
            .get("fileOffset")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if fil_offset == 0 {
            return;
        }
        let total = self.image.header.total_image_size as u64;
        if total == 0 {
            return;
        }
        let duration = self.start_time.elapsed().as_secs_f64();
        if duration <= 0.0 {
            return;
        }
        let bytes_per_second = fil_offset as f64 / duration;
        if bytes_per_second <= 0.0 {
            return;
        }
        let percentage = ((fil_offset as f64 / total as f64) * 10_000.0).round() / 100.0;
        let remaining =
            ((total.saturating_sub(fil_offset)) as f64 / bytes_per_second).round() as u64;
        logger().info(
            &format!(
                "OTA update of '{}' at {}%, {} seconds remaining",
                self.ieee_addr, percentage, remaining
            ),
            NS,
        );
        self.progress(percentage as u32, remaining);
    }
}

fn insert_some(map: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        map.insert(key.to_string(), value);
    }
}

fn zdo_status_error(response: &Value) -> String {
    let code = response.get(0).and_then(Value::as_u64).unwrap_or(0) as u8;
    let name = ZdoStatus::from_u8(code)
        .map(ZdoStatus::name)
        .unwrap_or("UNKNOWN");
    format!("Status '{name}'")
}

fn matches_ts_model(model_id: &str) -> bool {
    model_id.starts_with("TS")
        && model_id[2..]
            .chars()
            .all(|character| character.is_ascii_digit())
}

fn matches_tz_name(name: &str) -> bool {
    name.starts_with("_TZ") && name.contains('_')
}

fn model_matches(model_id: &str, pattern: &str) -> bool {
    match pattern {
        "^3R.*?Z" => model_id.starts_with("3R") && model_id.ends_with('Z'),
        "lumi..*" => model_id.starts_with("lumi") && model_id.len() >= 6,
        other => model_id == other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::events::ZclPayload;
    use crate::controller::database::Database;
    use crate::controller::model::entity::ControllerAdapter;
    use crate::controller::model::group::Group;
    use crate::zspec::zcl::zcl_header::{FrameControl, Header};

    struct FakeAdapter {
        frames: Mutex<Vec<Frame>>,
        all_frames: Mutex<Vec<Frame>>,
    }

    /// Programmable OTA device for block/page streams. Block and page queues
    /// are consumed per waiter registration; `upgradeEndRequest` resolves once
    /// both queues are empty and an `imageBlockResponse` was observed.
    struct OtaFakeAdapter {
        frames: Mutex<Vec<Frame>>,
        block_requests: Mutex<std::collections::VecDeque<(u32, u8, u8)>>, // offset, max, tsn
        page_requests: Mutex<std::collections::VecDeque<(u32, u16, u8)>>, // offset, page size, tsn
        upgrade_sender: Mutex<Option<tokio::sync::oneshot::Sender<Result<ZclPayload, String>>>>,
        disconnect: AtomicBool,
        query_payload: ZclPayload,
        upgrade_payload: ZclPayload,
        manufacturer_code: u16,
        image_type: u16,
        file_version: u32,
    }

    impl OtaFakeAdapter {
        fn new(image: &OtaImage) -> Self {
            Self::with_blocks(image, vec![(0, 50, 0x12)])
        }

        fn with_blocks(image: &OtaImage, blocks: Vec<(u32, u8, u8)>) -> Self {
            Self::with_script(image, blocks, Vec::new())
        }

        fn with_pages(image: &OtaImage, pages: Vec<(u32, u16, u8)>) -> Self {
            Self::with_script(image, Vec::new(), pages)
        }

        fn empty(image: &OtaImage) -> Self {
            Self::with_script(image, Vec::new(), Vec::new())
        }

        fn with_script(
            image: &OtaImage,
            blocks: Vec<(u32, u8, u8)>,
            pages: Vec<(u32, u16, u8)>,
        ) -> Self {
            let header = &image.header;
            // fieldControl bit 0 = hardwareVersion present.
            let mut query_data = vec![1u8];
            query_data.extend_from_slice(&header.manufacturer_code.to_le_bytes());
            query_data.extend_from_slice(&header.image_type.to_le_bytes());
            query_data.extend_from_slice(&header.file_version.to_le_bytes());
            query_data
                .extend_from_slice(&header.minimum_hardware_version.unwrap_or(1).to_le_bytes());

            let mut upgrade_data = vec![ota::STATUS_SUCCESS];
            upgrade_data.extend_from_slice(&header.manufacturer_code.to_le_bytes());
            upgrade_data.extend_from_slice(&header.image_type.to_le_bytes());
            upgrade_data.extend_from_slice(&header.file_version.to_le_bytes());

            Self {
                frames: Mutex::new(Vec::new()),
                block_requests: Mutex::new(blocks.into()),
                page_requests: Mutex::new(pages.into()),
                upgrade_sender: Mutex::new(None),
                disconnect: AtomicBool::new(false),
                query_payload: ota_payload(ota::QUERY_NEXT_IMAGE_REQUEST_ID, 0x11, query_data),
                upgrade_payload: ota_payload(ota::UPGRADE_END_REQUEST_ID, 0x13, upgrade_data),
                manufacturer_code: header.manufacturer_code,
                image_type: header.image_type,
                file_version: header.file_version,
            }
        }

        fn block_payload(&self, offset: u32, max: u8, tsn: u8) -> ZclPayload {
            let mut block_data = vec![0u8];
            block_data.extend_from_slice(&self.manufacturer_code.to_le_bytes());
            block_data.extend_from_slice(&self.image_type.to_le_bytes());
            block_data.extend_from_slice(&self.file_version.to_le_bytes());
            block_data.extend_from_slice(&offset.to_le_bytes());
            block_data.push(max);
            ota_payload(ota::IMAGE_BLOCK_REQUEST_ID, tsn, block_data)
        }

        fn page_payload(&self, offset: u32, page_size: u16, tsn: u8) -> ZclPayload {
            let mut page_data = vec![0u8];
            page_data.extend_from_slice(&self.manufacturer_code.to_le_bytes());
            page_data.extend_from_slice(&self.image_type.to_le_bytes());
            page_data.extend_from_slice(&self.file_version.to_le_bytes());
            page_data.extend_from_slice(&offset.to_le_bytes());
            page_data.push(50);
            page_data.extend_from_slice(&page_size.to_le_bytes());
            page_data.extend_from_slice(&0u16.to_le_bytes());
            ota_payload(ota::IMAGE_PAGE_REQUEST_ID, tsn, page_data)
        }

        fn maybe_upgrade(&self) {
            if self.block_requests.lock().unwrap().is_empty()
                && self.page_requests.lock().unwrap().is_empty()
            {
                if let Some(sender) = self.upgrade_sender.lock().unwrap().take() {
                    let _ = sender.send(Ok(self.upgrade_payload.clone()));
                }
            }
        }
    }

    fn ota_payload(command_id: u8, tsn: u8, payload: Vec<u8>) -> ZclPayload {
        // `ZclPayload.data` carries the complete ZCL frame; the header is
        // parsed separately and `header.length` is the header size (3).
        let mut data = vec![0x01u8, tsn, command_id];
        data.extend_from_slice(&payload);
        ZclPayload {
            cluster_id: ota::GEN_OTA_CLUSTER_ID,
            data,
            header: Some(Header::new(
                FrameControl {
                    reserved_bits: 0,
                    frame_type: FrameType::SPECIFIC,
                    direction: Direction::CLIENT_TO_SERVER,
                    disable_default_response: false,
                    manufacturer_specific: false,
                },
                None,
                tsn,
                command_id,
            )),
            address: Value::String("0x00124b0000000001".to_string()),
            endpoint: 1,
            linkquality: 100,
            group_id: 0,
            was_broadcast: false,
            destination_endpoint: 1,
        }
    }

    impl ControllerAdapter for OtaFakeAdapter {
        fn has_zdo_message_overhead(&self) -> bool {
            false
        }
        fn send_zdo(
            &self,
            _ieee: &str,
            _nwk: u16,
            _cluster: u16,
            _payload: &[u8],
            _disable_response: bool,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, String>> + Send + '_>>
        {
            Box::pin(async move { Ok(json!([0, {}])) })
        }
        fn send_zcl_frame_to_endpoint(
            &self,
            _ieee: &str,
            _nwk: u16,
            _endpoint: u8,
            frame: &Frame,
            _timeout: u64,
            _disable_response: bool,
            _disable_recovery: bool,
            _source_endpoint: Option<u8>,
            _profile_id: Option<u16>,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<Option<ZclPayload>, String>> + Send + '_>,
        > {
            self.frames.lock().unwrap().push(frame.clone());
            if frame.command.name == "imageBlockResponse" {
                self.maybe_upgrade();
            }
            let tsn = frame.header.transaction_sequence_number;
            Box::pin(async move { Ok(Some(response_payload(ota::GEN_OTA_CLUSTER_ID, tsn))) })
        }
        fn send_zcl_frame_to_group(
            &self,
            _group_id: u16,
            _frame: &Frame,
            _source_endpoint: Option<u8>,
            _profile_id: Option<u16>,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + '_>>
        {
            Box::pin(async move { Ok(()) })
        }
        fn send_zcl_frame_to_all(
            &self,
            _endpoint: u8,
            _frame: &Frame,
            _source_endpoint: u8,
            _destination: u16,
            _profile_id: Option<u16>,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + '_>>
        {
            Box::pin(async move { Ok(()) })
        }

        fn wait_for_zcl(
            &self,
            _network_address: u16,
            _endpoint: u8,
            _cluster_id: u16,
            command_id: u8,
            _default_rsp_command_id: Option<u8>,
            timeout: u64,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<
                        Output = Result<
                            (
                                u64,
                                tokio::sync::oneshot::Receiver<Result<ZclPayload, String>>,
                            ),
                            String,
                        >,
                    > + Send
                    + '_,
            >,
        > {
            if self.disconnect.load(Ordering::SeqCst)
                && matches!(
                    command_id,
                    ota::IMAGE_BLOCK_REQUEST_ID | ota::IMAGE_PAGE_REQUEST_ID
                )
            {
                let (sender, receiver) = tokio::sync::oneshot::channel();
                let _ = sender.send(Err("adapter disconnected".to_owned()));
                return Box::pin(async move { Ok((1, receiver)) });
            }
            let payload = match command_id {
                ota::QUERY_NEXT_IMAGE_REQUEST_ID => Some(self.query_payload.clone()),
                ota::IMAGE_BLOCK_REQUEST_ID => self
                    .block_requests
                    .lock()
                    .unwrap()
                    .pop_front()
                    .map(|(offset, max, tsn)| self.block_payload(offset, max, tsn)),
                ota::IMAGE_PAGE_REQUEST_ID => self
                    .page_requests
                    .lock()
                    .unwrap()
                    .pop_front()
                    .map(|(offset, size, tsn)| self.page_payload(offset, size, tsn)),
                _ => None,
            };
            let (sender, receiver) = tokio::sync::oneshot::channel();
            if let Some(payload) = payload {
                let _ = sender.send(Ok(payload));
            } else if command_id == ota::UPGRADE_END_REQUEST_ID {
                *self.upgrade_sender.lock().unwrap() = Some(sender);
            } else {
                // Mirror the adapter waitress timeout instead of holding a
                // sender forever.
                tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(timeout)).await;
                    let _ = sender.send(Err(format!("Timeout after {timeout}ms")));
                });
            }
            Box::pin(async move { Ok((1, receiver)) })
        }
    }

    #[tokio::test]
    async fn ota_notify_and_block_session_complete_offline() {
        let _lock = crate::controller::model::test_support::serial();
        let path = std::env::temp_dir().join(format!(
            "z2m-ota-model-{}.db",
            crate::utils::datetime::now_ms()
        ));
        Entity::inject_database(Arc::new(Mutex::new(Database::open(&path))));
        Device::reset_cache();
        Group::reset_cache();

        let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.upstream/zigbee-herdsman/test/data/zbminir2_v1.0.8.ota");
        if !fixture.is_file() {
            return;
        }
        let image = ota::parse_ota_image(&std::fs::read(fixture).unwrap()).unwrap();
        let adapter = Arc::new(OtaFakeAdapter::new(&image));
        Entity::inject_adapter(adapter.clone());

        let device = Device::create(
            DeviceType::Router,
            "0x00124b0000000001",
            0x1234,
            Some(0x1234),
            Some("Test".to_string()),
            Some("Mains (single phase)".to_string()),
            Some("TEST".to_string()),
            InterviewState::Successful,
            None,
        )
        .unwrap();
        let endpoint = device.create_endpoint(1).unwrap();
        endpoint
            .output_clusters
            .lock()
            .unwrap()
            .push(ota::GEN_OTA_CLUSTER_ID);

        let (payload, tsn) = device.notify_ota(&endpoint).await.unwrap();
        assert_eq!(tsn, 0x11);
        assert_eq!(payload["manufacturerCode"], image.header.manufacturer_code);

        let progress = Arc::new(Mutex::new(Vec::new()));
        let progress_clone = progress.clone();
        let on_progress: Arc<dyn Fn(u32, u64) + Send + Sync> = Arc::new(move |value, remaining| {
            progress_clone.lock().unwrap().push((value, remaining));
        });
        let abort = Arc::new(AtomicBool::new(false));
        let result = device
            .update_ota(
                Some(image.clone()),
                &payload,
                tsn,
                OtaDataSettings {
                    request_timeout: 5_000,
                    response_delay: 0,
                    base_size: 50,
                },
                abort,
                on_progress,
                Some(endpoint.clone()),
            )
            .await
            .unwrap();

        assert_eq!(result.0.file_version, image.header.file_version);
        assert_eq!(
            result.1.as_ref().map(|to| to.file_version),
            Some(image.header.file_version)
        );
        let frames = adapter.frames.lock().unwrap();
        let names: Vec<&str> = frames
            .iter()
            .map(|frame| frame.command.name.as_str())
            .collect();
        assert!(names.contains(&"imageNotify"));
        assert!(names.contains(&"queryNextImageResponse"));
        assert!(names.contains(&"imageBlockResponse"));
        assert!(names.contains(&"upgradeEndResponse"));
        assert!(progress
            .lock()
            .unwrap()
            .iter()
            .any(|(value, _)| *value == 100));
    }

    #[tokio::test]
    async fn ota_abort_sends_abort_block_status() {
        let _lock = crate::controller::model::test_support::serial();
        let path = std::env::temp_dir().join(format!(
            "z2m-ota-abort-{}.db",
            crate::utils::datetime::now_ms()
        ));
        Entity::inject_database(Arc::new(Mutex::new(Database::open(&path))));
        Device::reset_cache();
        Group::reset_cache();

        let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.upstream/zigbee-herdsman/test/data/zbminir2_v1.0.8.ota");
        if !fixture.is_file() {
            return;
        }
        let image = ota::parse_ota_image(&std::fs::read(fixture).unwrap()).unwrap();
        let adapter = Arc::new(OtaFakeAdapter::new(&image));
        Entity::inject_adapter(adapter.clone());

        let device = Device::create(
            DeviceType::Router,
            "0x00124b0000000001",
            0x1234,
            Some(0x1234),
            Some("Test".to_string()),
            Some("Mains (single phase)".to_string()),
            Some("TEST".to_string()),
            InterviewState::Successful,
            None,
        )
        .unwrap();
        let endpoint = device.create_endpoint(1).unwrap();
        endpoint
            .output_clusters
            .lock()
            .unwrap()
            .push(ota::GEN_OTA_CLUSTER_ID);

        let (payload, tsn) = device.notify_ota(&endpoint).await.unwrap();
        let abort = Arc::new(AtomicBool::new(true));
        let error = device
            .update_ota(
                Some(image),
                &payload,
                tsn,
                OtaDataSettings {
                    request_timeout: 5_000,
                    response_delay: 0,
                    base_size: 50,
                },
                abort,
                Arc::new(|_, _| {}),
                Some(endpoint),
            )
            .await
            .unwrap_err();
        assert!(error.contains("abort"), "{error}");
        let frames = adapter.frames.lock().unwrap();
        let abort_frame = frames
            .iter()
            .find(|frame| {
                frame.command.name == "imageBlockResponse"
                    && frame.payload.get("status").and_then(Value::as_u64)
                        == Some(ota::STATUS_ABORT as u64)
            })
            .expect("abort block response");
        assert_eq!(abort_frame.header.transaction_sequence_number, 0x12);
    }

    fn ota_test_device(adapter: Arc<OtaFakeAdapter>, name: &str) -> (Arc<Device>, Arc<Endpoint>) {
        let path = std::env::temp_dir().join(format!(
            "z2m-ota-{name}-{}.db",
            crate::utils::datetime::now_ms()
        ));
        Entity::inject_database(Arc::new(Mutex::new(Database::open(&path))));
        Device::reset_cache();
        Group::reset_cache();
        Entity::inject_adapter(adapter);
        let device = Device::create(
            DeviceType::Router,
            "0x00124b0000000001",
            0x1234,
            Some(0x1234),
            Some("Test".to_string()),
            Some("Mains (single phase)".to_string()),
            Some("TEST".to_string()),
            InterviewState::Successful,
            None,
        )
        .unwrap();
        let endpoint = device.create_endpoint(1).unwrap();
        endpoint
            .output_clusters
            .lock()
            .unwrap()
            .push(ota::GEN_OTA_CLUSTER_ID);
        (device, endpoint)
    }

    fn ota_fixture() -> Option<OtaImage> {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.upstream/zigbee-herdsman/test/data/zbminir2_v1.0.8.ota");
        path.is_file()
            .then(|| ota::parse_ota_image(&std::fs::read(path).unwrap()).unwrap())
    }

    fn ota_block_frames(adapter: &OtaFakeAdapter) -> Vec<(u32, u32, u8)> {
        adapter
            .frames
            .lock()
            .unwrap()
            .iter()
            .filter(|frame| frame.command.name == "imageBlockResponse")
            .filter_map(|frame| {
                Some((
                    frame.payload.get("fileOffset")?.as_u64()? as u32,
                    frame.payload.get("dataSize")?.as_u64()? as u32,
                    frame.header.transaction_sequence_number,
                ))
            })
            .collect()
    }

    #[tokio::test]
    async fn ota_schedule_is_explicit_and_not_persisted() {
        let _lock = crate::controller::model::test_support::serial();
        let Some(image) = ota_fixture() else { return };
        let adapter = Arc::new(OtaFakeAdapter::empty(&image));
        let (device, _endpoint) = ota_test_device(adapter, "schedule");
        let source = OtaSource {
            url: Some("https://example.invalid/fw.ota".to_owned()),
            downgrade: false,
        };
        device.schedule_ota(source.clone()).unwrap();
        assert_eq!(device.scheduled_ota(), Some(source));
        assert!(!device.ota_in_progress());
        let entry = device.test_database_entry();
        assert!(entry.get("scheduledOta").is_none());
        assert!(entry.get("scheduled_ota").is_none());
        device.unschedule_ota();
        assert!(device.scheduled_ota().is_none());
    }

    #[tokio::test]
    async fn ota_repeated_blocks_and_short_tail() {
        let _lock = crate::controller::model::test_support::serial();
        let Some(image) = ota_fixture() else { return };
        let total = image.header.total_image_size;
        let adapter = Arc::new(OtaFakeAdapter::with_blocks(
            &image,
            vec![(0, 50, 0x21), (50, 50, 0x22), (total - 10, 50, 0x23)],
        ));
        let (device, endpoint) = ota_test_device(adapter.clone(), "blocks");
        let (payload, tsn) = device.notify_ota(&endpoint).await.unwrap();
        let result = device
            .update_ota(
                Some(image.clone()),
                &payload,
                tsn,
                OtaDataSettings {
                    request_timeout: 5_000,
                    response_delay: 0,
                    base_size: 50,
                },
                Arc::new(AtomicBool::new(false)),
                Arc::new(|_, _| {}),
                Some(endpoint),
            )
            .await
            .unwrap();
        assert_eq!(
            result.1.as_ref().map(|to| to.file_version),
            Some(image.header.file_version)
        );
        assert_eq!(
            ota_block_frames(&adapter),
            vec![(0, 50, 0x21), (50, 50, 0x22), (total - 10, 10, 0x23)]
        );
        assert!(!device.ota_in_progress());
        assert!(device.scheduled_ota().is_none());
    }

    #[tokio::test]
    async fn ota_multiple_pages_then_upgrade_end() {
        let _lock = crate::controller::model::test_support::serial();
        let Some(image) = ota_fixture() else { return };
        let adapter = Arc::new(OtaFakeAdapter::with_pages(
            &image,
            vec![(0, 120, 0x31), (120, 120, 0x32)],
        ));
        let (device, endpoint) = ota_test_device(adapter.clone(), "pages");
        let (payload, tsn) = device.notify_ota(&endpoint).await.unwrap();
        let result = device
            .update_ota(
                Some(image.clone()),
                &payload,
                tsn,
                OtaDataSettings {
                    request_timeout: 5_000,
                    response_delay: 0,
                    base_size: 50,
                },
                Arc::new(AtomicBool::new(false)),
                Arc::new(|_, _| {}),
                Some(endpoint),
            )
            .await
            .unwrap();
        assert!(result.1.is_some());
        assert_eq!(
            ota_block_frames(&adapter),
            vec![
                (0, 50, 0x31),
                (50, 50, 0x31),
                (100, 20, 0x31),
                (120, 50, 0x32),
                (170, 50, 0x32),
                (220, 20, 0x32),
            ]
        );
    }

    #[tokio::test]
    async fn ota_page_at_end_fails_instead_of_looping() {
        let _lock = crate::controller::model::test_support::serial();
        let Some(image) = ota_fixture() else { return };
        let total = image.header.total_image_size;
        let adapter = Arc::new(OtaFakeAdapter::with_pages(&image, vec![(total, 100, 0x71)]));
        let (device, endpoint) = ota_test_device(adapter, "page-end");
        let (payload, tsn) = device.notify_ota(&endpoint).await.unwrap();
        let error = device
            .update_ota(
                Some(image),
                &payload,
                tsn,
                OtaDataSettings {
                    request_timeout: 5_000,
                    response_delay: 0,
                    base_size: 50,
                },
                Arc::new(AtomicBool::new(false)),
                Arc::new(|_, _| {}),
                Some(endpoint),
            )
            .await
            .unwrap_err();
        assert!(error.contains("no progress"), "{error}");
        assert!(!device.ota_in_progress());
    }

    #[tokio::test]
    async fn ota_block_timeout_is_bounded_and_not_success() {
        let _lock = crate::controller::model::test_support::serial();
        let Some(image) = ota_fixture() else { return };
        let adapter = Arc::new(OtaFakeAdapter::empty(&image));
        let (device, endpoint) = ota_test_device(adapter, "timeout");
        let (payload, tsn) = device.notify_ota(&endpoint).await.unwrap();
        let started = std::time::Instant::now();
        let error = device
            .update_ota(
                Some(image),
                &payload,
                tsn,
                OtaDataSettings {
                    request_timeout: 50,
                    response_delay: 0,
                    base_size: 50,
                },
                Arc::new(AtomicBool::new(false)),
                Arc::new(|_, _| {}),
                Some(endpoint),
            )
            .await
            .unwrap_err();
        assert!(error.contains("did not start/finish"), "{error}");
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        assert!(!device.ota_in_progress());
        assert!(device.scheduled_ota().is_none());
    }

    #[tokio::test]
    async fn ota_transfer_does_not_block_concurrent_bridge_work() {
        use std::sync::atomic::AtomicUsize;
        let _lock = crate::controller::model::test_support::serial();
        let Some(image) = ota_fixture() else { return };
        let blocks = (0..20)
            .map(|index| (index * 50, 50u8, 0x60 + index as u8))
            .collect();
        let adapter = Arc::new(OtaFakeAdapter::with_blocks(&image, blocks));
        let (device, endpoint) = ota_test_device(adapter, "non-blocking");
        let (payload, tsn) = device.notify_ota(&endpoint).await.unwrap();

        let stop = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicUsize::new(0));
        let worker = {
            let stop = stop.clone();
            let progress = progress.clone();
            tokio::spawn(async move {
                while !stop.load(Ordering::SeqCst) {
                    // The bridge's report/model path and MQTT/state readers use
                    // these lookups; they must keep running during the transfer.
                    let _ = Device::by_ieee_addr("0x00124b0000000001", false);
                    let _ = Entity::adapter();
                    progress.fetch_add(1, Ordering::SeqCst);
                    tokio::task::yield_now().await;
                }
            })
        };

        device
            .update_ota(
                Some(image),
                &payload,
                tsn,
                OtaDataSettings {
                    request_timeout: 5_000,
                    response_delay: 2,
                    base_size: 50,
                },
                Arc::new(AtomicBool::new(false)),
                Arc::new(|_, _| {}),
                Some(endpoint),
            )
            .await
            .unwrap();
        stop.store(true, Ordering::SeqCst);
        worker.await.unwrap();
        assert!(
            progress.load(Ordering::SeqCst) > 10,
            "concurrent bridge work made no progress during OTA"
        );
    }

    #[tokio::test]
    async fn ota_link_loss_is_bounded_and_not_success() {
        let _lock = crate::controller::model::test_support::serial();
        let Some(image) = ota_fixture() else { return };
        let adapter = Arc::new(OtaFakeAdapter::new(&image));
        adapter.disconnect.store(true, Ordering::SeqCst);
        let (device, endpoint) = ota_test_device(adapter, "link-loss");
        let (payload, tsn) = device.notify_ota(&endpoint).await.unwrap();
        let error = device
            .update_ota(
                Some(image),
                &payload,
                tsn,
                OtaDataSettings {
                    request_timeout: 5_000,
                    response_delay: 0,
                    base_size: 50,
                },
                Arc::new(AtomicBool::new(false)),
                Arc::new(|_, _| {}),
                Some(endpoint),
            )
            .await
            .unwrap_err();
        assert!(error.contains("disconnected"), "{error}");
        assert!(!device.ota_in_progress());
        assert!(device.scheduled_ota().is_none());
    }

    impl FakeAdapter {
        fn new() -> Self {
            Self {
                frames: Mutex::new(Vec::new()),
                all_frames: Mutex::new(Vec::new()),
            }
        }
    }

    fn response_payload(cluster_id: u16, tsn: u8) -> ZclPayload {
        ZclPayload {
            cluster_id,
            data: vec![0, 0],
            header: Some(Header::new(
                FrameControl {
                    reserved_bits: 0,
                    frame_type: FrameType::GLOBAL,
                    direction: Direction::SERVER_TO_CLIENT,
                    disable_default_response: true,
                    manufacturer_specific: false,
                },
                None,
                tsn,
                11,
            )),
            address: Value::String("0x00124b0000000001".to_string()),
            endpoint: 1,
            linkquality: 0,
            group_id: 0,
            was_broadcast: false,
            destination_endpoint: 1,
        }
    }

    impl ControllerAdapter for FakeAdapter {
        fn has_zdo_message_overhead(&self) -> bool {
            false
        }
        fn send_zdo(
            &self,
            _ieee: &str,
            _nwk: u16,
            _cluster: u16,
            _payload: &[u8],
            _disable_response: bool,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, String>> + Send + '_>>
        {
            Box::pin(async move { Ok(json!([0, {}])) })
        }
        fn send_zcl_frame_to_endpoint(
            &self,
            _ieee: &str,
            _nwk: u16,
            _endpoint: u8,
            frame: &Frame,
            _timeout: u64,
            _disable_response: bool,
            _disable_recovery: bool,
            _source_endpoint: Option<u8>,
            _profile_id: Option<u16>,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<Option<ZclPayload>, String>> + Send + '_>,
        > {
            self.frames.lock().unwrap().push(frame.clone());
            let tsn = frame.header.transaction_sequence_number;
            Box::pin(async move { Ok(Some(response_payload(6, tsn))) })
        }
        fn send_zcl_frame_to_group(
            &self,
            _group_id: u16,
            frame: &Frame,
            _source_endpoint: Option<u8>,
            _profile_id: Option<u16>,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + '_>>
        {
            self.frames.lock().unwrap().push(frame.clone());
            Box::pin(async move { Ok(()) })
        }
        fn send_zcl_frame_to_all(
            &self,
            _endpoint: u8,
            frame: &Frame,
            _source_endpoint: u8,
            _destination: u16,
            _profile_id: Option<u16>,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + '_>>
        {
            self.all_frames.lock().unwrap().push(frame.clone());
            Box::pin(async move { Ok(()) })
        }
    }

    #[tokio::test]
    async fn device_endpoint_group_roundtrip_and_write_frame() {
        let _lock = crate::controller::model::test_support::serial();
        let path =
            std::env::temp_dir().join(format!("z2m-model-{}.db", crate::utils::datetime::now_ms()));
        Entity::inject_database(Arc::new(Mutex::new(Database::open(&path))));
        let adapter = Arc::new(FakeAdapter::new());
        Entity::inject_adapter(adapter.clone());
        Device::reset_cache();
        Group::reset_cache();

        let device = Device::create(
            DeviceType::Router,
            "0x00124b0000000001",
            0x1234,
            Some(0x1234),
            Some("Test".to_string()),
            Some("Mains (single phase)".to_string()),
            Some("TEST".to_string()),
            InterviewState::Successful,
            None,
        )
        .expect("create device");

        assert_eq!(
            Device::by_ieee_addr("0x00124b0000000001", false)
                .unwrap()
                .id(),
            device.id()
        );
        assert_eq!(
            Device::by_network_address(0x1234, false).unwrap().id(),
            device.id()
        );
        assert_eq!(Device::by_type(DeviceType::Router).len(), 1);

        let endpoint = device.create_endpoint(1).expect("create endpoint");
        assert!(device.get_endpoint(1).is_some());
        endpoint
            .save_cluster_attribute_key_value(Value::from("genBasic"), json!({"modelId": "TEST"}));
        assert_eq!(
            endpoint.get_cluster_attribute_value(Value::from("genBasic"), Value::from("modelId")),
            Some(json!("TEST"))
        );

        // Frame construction via a real write.
        endpoint
            .write(
                Value::from("genOnOff"),
                json!({"onTime": 5}),
                Some(crate::controller::model::endpoint::Options {
                    disable_response: Some(true),
                    timeout: Some(1000),
                    ..Default::default()
                }),
            )
            .await
            .expect("write");
        let frames = adapter.frames.lock().unwrap();
        let written = frames.last().expect("frame");
        assert_eq!(written.cluster.name, "genOnOff");
        assert_eq!(written.command.name, "write");
        assert_eq!(written.payload[0]["attrId"], json!(0x4001));
        assert_eq!(written.payload[0]["attrData"], json!(5));
        drop(frames);

        let group = Group::create(10).expect("create group");
        group.add_member(&endpoint);
        assert!(group.has_member(&endpoint));
        group
            .write(Value::from("genOnOff"), json!({"onTime": 6}), None)
            .await
            .expect("group write");
        assert_eq!(group.members().len(), 1);

        // DB round-trip.
        device.save(true);
        group.save(true);
        Device::reset_cache();
        Group::reset_cache();
        let reloaded = Device::by_ieee_addr("0x00124b0000000001", false).expect("reload device");
        assert_eq!(reloaded.id(), device.id());
        let reloaded_endpoint = reloaded.get_endpoint(1).expect("reload endpoint");
        assert_eq!(
            reloaded_endpoint
                .get_cluster_attribute_value(Value::from("genBasic"), Value::from("modelId")),
            Some(json!("TEST"))
        );
        let reloaded_group = Group::by_group_id(10).expect("reload group");
        assert_eq!(reloaded_group.members().len(), 1);

        // changeIeeeAddress keeps the registry and endpoints in sync.
        reloaded.change_ieee_address("0x00124b0000000002".to_string());
        assert!(Device::by_ieee_addr("0x00124b0000000001", false).is_none());
        let changed = Device::by_ieee_addr("0x00124b0000000002", false).expect("changed");
        assert_eq!(
            *changed
                .get_endpoint(1)
                .unwrap()
                .device_ieee_address
                .lock()
                .unwrap(),
            "0x00124b0000000002"
        );

        let _ = std::fs::remove_file(path);
    }

    #[tokio::test]
    async fn green_power_endpoint_242_broadcasts_command_response() {
        let _lock = crate::controller::model::test_support::serial();
        let path = std::env::temp_dir().join(format!(
            "z2m-model-gp-{}.db",
            crate::utils::datetime::now_ms()
        ));
        Entity::inject_database(Arc::new(Mutex::new(Database::open(&path))));
        let adapter = Arc::new(FakeAdapter::new());
        Entity::inject_adapter(adapter.clone());
        Device::reset_cache();
        Group::reset_cache();

        let device = Device::create(
            DeviceType::GreenPower,
            "0x0000000000000002",
            0x1234,
            None,
            None,
            None,
            Some("GreenPower_2".to_string()),
            InterviewState::Successful,
            Some(vec![0x11; 16]),
        )
        .expect("create green power device");
        let endpoint = device.create_endpoint(242).expect("create endpoint 242");
        assert!(!endpoint.has_pending_requests());

        endpoint
            .command_response(
                Value::from("greenPower"),
                Value::from("commisioningMode"),
                json!({"options": 0x0b, "commisioningWindow": 180}),
                None,
                Some(7),
            )
            .await
            .expect("command response broadcast");

        let frames = adapter.all_frames.lock().unwrap();
        assert_eq!(frames.len(), 1);
        let frame = &frames[0];
        assert_eq!(frame.cluster.name, "greenPower");
        assert_eq!(frame.command.name, "commisioningMode");
        assert_eq!(frame.header.transaction_sequence_number, 7);
        assert_eq!(frame.payload["options"], json!(0x0b));
        assert_eq!(frame.payload["commisioningWindow"], json!(180));
        drop(frames);
        assert!(!endpoint.has_pending_requests());

        let _ = std::fs::remove_file(path);
    }
}
