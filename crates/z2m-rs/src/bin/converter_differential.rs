//! Rust replay for the Virtual Node differential fixture.
//!
//! Reads the same `z2m-rs-trace-fixture/1` / `cases` fixture as
//! `tools/virtual-node/run.mjs`, executes it through the production converter
//! dispatcher with `OfflineMockTransport`, and writes a comparable JSON result.
//!
//! No coordinator, serial port, MQTT broker or Home Assistant is contacted.
//!
//! ```text
//! converter_differential --fixture trace.json --out rust-result.json \
//!   --artifact target/converter-artifact --external tools/bench/fixtures/... \
//!   --herdsman .upstream/zigbee2mqtt/node_modules/zigbee-herdsman
//! ```

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use converter_artifact::{
    read_database, CacheConfig, FetchError, LazyConfig, ModuleFetcher, ModuleRecord,
};
use serde_json::{json, Value};
use zigbee_apiarist::controller::database::{Database, DeviceType};
use zigbee_apiarist::controller::model::device::{Device as ZhDevice, InterviewState};
use zigbee_apiarist::controller::model::entity::inject_database;
use zigbee_converters::{ConvertData, ConvertMeta, ToMeta, ToTarget};

use z2m_rs::converter::{
    ConverterDispatcher, DispatcherConfig, OfflineMockTransport, PreparedDefinition,
};
use zigbee_converters::{OnEventBaseData, OnEventEvent};

struct Source {
    dir: PathBuf,
}

impl ModuleFetcher for Source {
    fn fetch(&self, module: &ModuleRecord) -> Result<Vec<u8>, FetchError> {
        std::fs::read(self.dir.join(&module.file)).map_err(|_| FetchError::NotFound)
    }
}

fn arg(name: &str, fallback: &str) -> String {
    let mut iter = std::env::args().skip(1);
    while let Some(flag) = iter.next() {
        if flag == name {
            return iter.next().expect("missing value");
        }
    }
    fallback.to_owned()
}

struct CountingAlloc;

static ALLOC_LIVE: AtomicU64 = AtomicU64::new(0);
static ALLOC_PEAK: AtomicU64 = AtomicU64::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            let live = ALLOC_LIVE.fetch_add(layout.size() as u64, Ordering::Relaxed)
                + layout.size() as u64;
            ALLOC_PEAK.fetch_max(live, Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        ALLOC_LIVE.fetch_sub(layout.size() as u64, Ordering::Relaxed);
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let next = unsafe { System.realloc(pointer, layout, new_size) };
        if !next.is_null() {
            if new_size >= layout.size() {
                let delta = (new_size - layout.size()) as u64;
                let live = ALLOC_LIVE.fetch_add(delta, Ordering::Relaxed) + delta;
                ALLOC_PEAK.fetch_max(live, Ordering::Relaxed);
            } else {
                ALLOC_LIVE.fetch_sub((layout.size() - new_size) as u64, Ordering::Relaxed);
            }
        }
        next
    }
}

#[global_allocator]
static ALLOCATOR: CountingAlloc = CountingAlloc;

fn mem_sample(dispatcher: &ConverterDispatcher) -> Value {
    let mut rss = 0u64;
    let mut vm = 0u64;
    let mut vm_peak = 0u64;
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            let (key, value) = line.split_once(':').unwrap_or((line, ""));
            let parsed = value
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok());
            match key {
                "VmRSS" => rss = parsed.unwrap_or(0),
                "VmSize" => vm = parsed.unwrap_or(0),
                "VmPeak" => vm_peak = parsed.unwrap_or(0),
                _ => {}
            }
        }
    }
    let mut anon = 0u64;
    let mut dirty = 0u64;
    if let Ok(rollup) = std::fs::read_to_string("/proc/self/smaps_rollup") {
        for line in rollup.lines() {
            let (key, value) = line.split_once(':').unwrap_or((line, ""));
            let parsed = value
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok());
            match key {
                "Anonymous" => anon = parsed.unwrap_or(0),
                "Private_Dirty" => dirty = parsed.unwrap_or(0),
                _ => {}
            }
        }
    }
    let snapshot = dispatcher.runtime_snapshot();
    json!({
        "rss_kb": rss,
        "vm_kb": vm,
        "vm_peak_kb": vm_peak,
        "anonymous_kb": anon,
        "private_dirty_kb": dirty,
        "rust_alloc_live_bytes": ALLOC_LIVE.load(Ordering::Relaxed),
        "rust_alloc_peak_bytes": ALLOC_PEAK.load(Ordering::Relaxed),
        "js_heap_live_bytes": snapshot.as_ref().map(|s| s.heap_live_bytes),
        "js_heap_peak_bytes": snapshot.as_ref().map(|s| s.heap_live_peak_bytes),
        "gc_collections": snapshot.as_ref().map(|s| s.gc_collections),
        "pending_jobs": snapshot.as_ref().map(|s| s.pending_jobs),
        "running_jobs": snapshot.as_ref().map(|s| s.running_jobs),
        "active_timers": snapshot.as_ref().map(|s| s.active_timers),
        "submitted": snapshot.as_ref().map(|s| s.submitted),
        "completed": snapshot.as_ref().map(|s| s.completed),
        "failed": snapshot.as_ref().map(|s| s.failed),
    })
}

fn write_mem_sample(
    out: &mut Option<std::io::BufWriter<std::fs::File>>,
    iteration: usize,
    id: &str,
    dispatcher: &ConverterDispatcher,
) {
    let Some(out) = out.as_mut() else { return };
    let mut value = mem_sample(dispatcher);
    value["iteration"] = json!(iteration);
    value["id"] = json!(id);
    let _ = writeln!(out, "{value}");
}

fn device_type(value: Option<&str>) -> DeviceType {
    match value {
        Some("Coordinator") => DeviceType::Coordinator,
        Some("Router") => DeviceType::Router,
        Some("EndDevice") => DeviceType::EndDevice,
        _ => DeviceType::Unknown,
    }
}

fn create_device(spec: &Value) -> Result<Arc<ZhDevice>, String> {
    let ieee = spec["ieeeAddr"]
        .as_str()
        .ok_or_else(|| "device.ieeeAddr missing".to_owned())?;
    let zh = ZhDevice::create(
        device_type(spec["type"].as_str()),
        ieee,
        spec["networkAddress"].as_u64().unwrap_or(0) as u16,
        spec["manufacturerID"].as_u64().map(|value| value as u16),
        spec["manufacturerName"].as_str().map(str::to_owned),
        spec["powerSource"].as_str().map(str::to_owned),
        spec["modelID"].as_str().map(str::to_owned),
        InterviewState::Successful,
        None,
    )?;
    if let Some(value) = spec["applicationVersion"].as_u64() {
        zh.set_application_version(value as u32);
    }
    if let Some(value) = spec["stackVersion"].as_u64() {
        zh.set_stack_version(value as u32);
    }
    if let Some(value) = spec["hardwareVersion"].as_u64() {
        zh.set_hardware_version(value as u32);
    }
    if let Some(value) = spec["zclVersion"].as_u64() {
        zh.set_zcl_version(value as u32);
    }
    if let Some(value) = spec["dateCode"].as_str() {
        zh.set_date_code(value.to_owned());
    }
    if let Some(value) = spec["softwareBuildID"].as_str() {
        zh.set_software_build_id(value.to_owned());
    }
    for endpoint in spec["endpoints"].as_array().into_iter().flatten() {
        let id = endpoint["id"].as_u64().unwrap_or(1) as u8;
        let zh_endpoint = zh.create_endpoint(id)?;
        if let Some(profile) = endpoint["profileID"].as_u64() {
            *zh_endpoint.profile_id.lock().unwrap() = Some(profile as u16);
        }
        if let Some(device) = endpoint["deviceID"].as_u64() {
            *zh_endpoint.device_id.lock().unwrap() = Some(device as u16);
        }
        if let Some(clusters) = endpoint["inputClusters"].as_array() {
            *zh_endpoint.input_clusters.lock().unwrap() = clusters
                .iter()
                .filter_map(Value::as_u64)
                .map(|value| value as u16)
                .collect();
        }
        if let Some(clusters) = endpoint["outputClusters"].as_array() {
            *zh_endpoint.output_clusters.lock().unwrap() = clusters
                .iter()
                .filter_map(Value::as_u64)
                .map(|value| value as u16)
                .collect();
        }
        if let Some(clusters) = endpoint.get("clusters") {
            *zh_endpoint.clusters.lock().unwrap() = clusters.clone();
        }
    }
    Ok(zh)
}

fn definition_spec(case: &Value) -> (String, String, Option<String>, Option<u32>) {
    let definition = &case["definition"];
    let source = definition["source"]
        .as_str()
        .unwrap_or("package")
        .to_owned();
    let model = definition["model"].as_str().unwrap_or_default().to_owned();
    let file = definition["file"].as_str().map(str::to_owned);
    let index = definition["index"].as_u64().map(|value| value as u32);
    (source, model, file, index)
}

fn cases_from_events(events: &[Value]) -> Vec<Value> {
    use std::collections::HashMap;
    let mut identities: HashMap<String, Value> = HashMap::new();
    let mut cases = Vec::new();
    for event in events {
        let kind = event["type"].as_str().unwrap_or_default();
        if kind == "definition_identity" {
            identities.insert(
                event["ieee"].as_str().unwrap_or_default().to_lowercase(),
                event.clone(),
            );
        } else if kind == "frame" {
            let key = event["ieee"].as_str().unwrap_or_default().to_lowercase();
            let Some(identity) = identities.get(&key) else {
                continue;
            };
            let fingerprint = &identity["fingerprint"];
            let external = identity["file"].is_null();
            cases.push(json!({
                "id": format!("frame-{}", event["seq"].as_u64().unwrap_or(0)),
                "kind": "fromZigbee",
                "whiteLabel": identity["whiteLabel"].as_bool().unwrap_or(false),
                "definition": {
                    "source": if external { "external" } else { "package" },
                    "file": identity["file"],
                    "index": identity["index"],
                    "model": fingerprint["model"],
                },
                "device": {
                    "ieeeAddr": event["ieee"],
                    "networkAddress": fingerprint["networkAddress"].as_u64().unwrap_or(0),
                    "modelID": fingerprint["model"],
                    "manufacturerName": fingerprint["manufacturer"],
                    "manufacturerID": fingerprint["manufacturerID"],
                    "type": fingerprint["type"],
                    "powerSource": fingerprint["powerSource"],
                    "applicationVersion": fingerprint["applicationVersion"],
                    "stackVersion": fingerprint["stackVersion"],
                    "hardwareVersion": fingerprint["hardwareVersion"],
                    "zclVersion": fingerprint["zclVersion"],
                    "dateCode": fingerprint["dateCode"],
                    "softwareBuildID": fingerprint["softwareBuildID"],
                    "endpoints": fingerprint["endpoints"],
                },
                "endpointId": event["endpoint"],
                "msg": {
                    "cluster": event["cluster"],
                    "type": event["messageType"],
                    "data": event["data"],
                    "linkquality": event["linkquality"].as_u64().unwrap_or(100),
                    "meta": {
                        "zclTransactionSequenceNumber": event["tsn"],
                        "manufacturerCode": event["manufacturerCode"],
                    },
                },
                "state": {},
                "options": {},
            }));
        }
    }
    cases
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let fixture_path = PathBuf::from(arg("--fixture", ""));
    let out_path = arg("--out", "-");
    let trace = std::env::args().any(|arg| arg == "--trace");
    let silent = std::env::args().any(|arg| arg == "--silent");
    let reuse_devices = std::env::args().any(|arg| arg == "--reuse-devices");
    let mem_only = std::env::args().any(|arg| arg == "--mem-only");
    let repeat: usize = arg("--repeat", "1").parse().unwrap_or(1);
    let mem_out = arg("--mem-out", "");
    let mem_every: usize = arg("--mem-every", "1000").parse().unwrap_or(1000).max(1);
    let heap_mb: usize = arg("--heap-mb", "32").parse().unwrap_or(32).max(1);
    let gc_every: usize = arg("--gc-every", "0").parse().unwrap_or(0);
    let artifact = PathBuf::from(arg("--artifact", "target/converter-artifact"));
    let herdsman = PathBuf::from(arg(
        "--herdsman",
        ".upstream/zigbee2mqtt/node_modules/zigbee-herdsman",
    ));
    let external = PathBuf::from(arg(
        "--external",
        "tools/bench/fixtures/external/L101Ze_z2m.js",
    ));
    let fixture: Value = serde_json::from_str(
        &std::fs::read_to_string(&fixture_path)
            .unwrap_or_else(|error| panic!("fixture {}: {error}", fixture_path.display())),
    )
    .expect("fixture JSON");
    let cases: Vec<Value> = if let Some(cases) = fixture["cases"].as_array() {
        cases.clone()
    } else {
        cases_from_events(
            fixture["events"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(&[]),
        )
    };

    let work = std::env::temp_dir().join(format!("z2m-differential-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).expect("work dir");
    inject_database(Arc::new(Mutex::new(Database::open(work.join("probe.db")))));
    ZhDevice::reset_cache();

    let transport = Arc::new(if silent {
        OfflineMockTransport::silent()
    } else {
        OfflineMockTransport::new()
    });
    // Cross-job replay must mirror the production endpoint persistence:
    // saveClusterAttributeKeyValue writes into the Rust endpoint cluster map.
    let devices_for_persistence: Arc<Mutex<HashMap<String, Arc<ZhDevice>>>> =
        Arc::new(Mutex::new(HashMap::new()));
    transport.set_cluster_sink({
        let devices = Arc::clone(&devices_for_persistence);
        Arc::new(
            move |ieee: &str, endpoint: u8, cluster: &str, list: &Value| {
                if let Some(device) = devices.lock().unwrap().get(ieee) {
                    if let Some(endpoint) = device.get_endpoint(endpoint) {
                        endpoint
                            .save_cluster_attribute_key_value(Value::from(cluster), list.clone());
                    }
                }
            },
        )
    });
    let database = work.join("database.db");
    std::fs::write(&database, b"").expect("empty database");
    let mut config = DispatcherConfig::new(&artifact, &herdsman);
    config.runtime.external_path = external.clone();
    config.runtime.heap_limit_bytes = heap_mb.saturating_mul(1 << 20);
    config.runtime.job_timeout = Duration::from_secs(60);
    config.runtime.host_timeout = Duration::from_secs(10);
    let dispatcher = ConverterDispatcher::start_lazy(
        config,
        transport.clone(),
        LazyConfig {
            artifact_dir: artifact.clone(),
            cache: CacheConfig::new(work.join("cache")),
            host_abi: 1,
            engine: "quickjs-oxide".to_owned(),
            engine_version: "0.5.0".to_owned(),
        },
        database.clone(),
        Arc::new(Source {
            dir: artifact.clone(),
        }),
        work.join("runtime"),
        true,
    )
    .await
    .unwrap_or_else(|error| panic!("dispatcher: {error}"));
    let _ = read_database(&database);

    let mut mem_writer = if mem_out.is_empty() {
        None
    } else {
        Some(std::io::BufWriter::new(
            std::fs::File::create(&mem_out).expect("memory output"),
        ))
    };
    let mut reused: HashMap<String, (Arc<ZhDevice>, PreparedDefinition)> = HashMap::new();
    let mut results = Vec::new();
    let total_cases = cases.len().saturating_mul(repeat);
    for (case_index, (pass, case)) in (0..repeat)
        .flat_map(|pass| cases.iter().map(move |case| (pass, case)))
        .enumerate()
    {
        let base_id = case["id"].as_str().unwrap_or("case");
        let id = if repeat > 1 {
            format!("{base_id}--{pass}")
        } else {
            base_id.to_owned()
        };
        let kind = case["kind"].as_str().unwrap_or("fromZigbee").to_owned();
        if case["skip"].as_bool().unwrap_or(false) {
            results.push(json!({
                "id": id,
                "kind": kind,
                "skipped": true,
                "reason": case["reason"],
                "ieee": case["ieee"],
            }));
            continue;
        }
        if mem_only {
            results.clear();
        }
        if gc_every > 0 && case_index > 0 && case_index % gc_every == 0 {
            let _ = dispatcher.force_gc();
        }
        if case_index % mem_every == 0 {
            write_mem_sample(&mut mem_writer, case_index, &id, &dispatcher);
        }
        let (source, model, _file, _index) = definition_spec(case);
        let ieee_spec = case["device"]["ieeeAddr"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let cached = if reuse_devices {
            reused.get(&ieee_spec).cloned()
        } else {
            None
        };
        let (device, prepared) = if let Some(cached) = cached {
            cached
        } else {
            // Each fixture case is an independent device population. A fresh
            // database prevents a previous case from being re-loaded after the
            // device cache is reset (Device::create rejects duplicate IEEEs).
            inject_database(Arc::new(Mutex::new(Database::open(
                work.join(format!("case-{case_index}.db")),
            ))));
            ZhDevice::reset_cache();
            let device_spec = case["device"].clone();
            let device = match create_device(&device_spec) {
                Ok(device) => device,
                Err(error) => {
                    results.push(json!({"id": id, "kind": kind, "error": error}));
                    continue;
                }
            };
            devices_for_persistence
                .lock()
                .unwrap()
                .insert(device.ieee_addr(), Arc::clone(&device));
            let prepared = match dispatcher.pair_device(&device).await {
                Ok(prepared) => prepared,
                Err(error) => {
                    results.push(json!({"id": id, "kind": kind, "error": error}));
                    continue;
                }
            };
            if reuse_devices {
                reused.insert(ieee_spec.clone(), (Arc::clone(&device), prepared.clone()));
            }
            (device, prepared)
        };
        transport.set_interview_error(case["hostErrors"]["interview"].as_str().map(str::to_owned));
        let calls_before = transport.calls().len();
        let ieee = device.ieee_addr();
        let endpoint_id = case["endpointId"].as_u64().unwrap_or(1) as u8;
        if trace {
            let device_spec_value = case["device"].clone();
            let fingerprint = json!({
                "ieeeAddr": device_spec_value["ieeeAddr"],
                "networkAddress": device_spec_value["networkAddress"],
                "model": device_spec_value["modelID"],
                "manufacturer": device_spec_value["manufacturerName"],
                "manufacturerID": device_spec_value["manufacturerID"],
                "type": device_spec_value["type"],
                "powerSource": device_spec_value["powerSource"],
                "applicationVersion": device_spec_value["applicationVersion"],
                "stackVersion": device_spec_value["stackVersion"],
                "hardwareVersion": device_spec_value["hardwareVersion"],
                "zclVersion": device_spec_value["zclVersion"],
                "dateCode": device_spec_value["dateCode"],
                "softwareBuildID": device_spec_value["softwareBuildID"],
                "endpoints": device_spec_value["endpoints"],
            });
            z2m_rs::util::hil_evidence::definition_identity(
                &ieee,
                prepared.locator.file.as_deref(),
                prepared.locator.index,
                &prepared.metadata.model,
                &prepared.metadata.vendor,
                dispatcher.is_white_label(&device),
                &fingerprint,
            );
            if kind == "fromZigbee" {
                // A set/configure call has no inbound frame; replaying an empty
                // frame would create a false converter case.
                let msg = &case["msg"];
                let raw: Vec<u8> = case["rawData"]
                    .as_str()
                    .map(|value| {
                        value
                            .as_bytes()
                            .chunks(2)
                            .filter_map(|pair| {
                                std::str::from_utf8(pair)
                                    .ok()
                                    .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                z2m_rs::util::hil_evidence::frame(
                    &ieee,
                    endpoint_id,
                    &msg["cluster"],
                    msg["type"].as_str().unwrap_or("attributeReport"),
                    msg["meta"]["zclTransactionSequenceNumber"]
                        .as_u64()
                        .map(|value| value as u8),
                    msg["meta"]["manufacturerCode"]
                        .as_u64()
                        .map(|value| value as u16),
                    msg["linkquality"].as_u64().unwrap_or(100) as u8,
                    &raw,
                    &msg["data"],
                );
            }
        }
        let published = Arc::new(Mutex::new(Vec::<Value>::new()));
        let publish_sink = Arc::clone(&published);
        let publish: zigbee_converters::PublishCallback = Arc::new(move |payload| {
            let sink = Arc::clone(&publish_sink);
            Box::pin(async move {
                sink.lock().unwrap().push(payload);
            })
        });
        let preconfigure = kind == "configureThenFromZigbee";
        if preconfigure {
            if let Err(error) = dispatcher
                .configure(&source, &model, &prepared.locator, Arc::clone(&device))
                .await
            {
                results.push(json!({"id": id, "kind": kind, "error": error}));
                continue;
            }
        }
        let effective_kind = if preconfigure {
            "fromZigbee"
        } else {
            kind.as_str()
        };
        let outcome = match effective_kind {
            "fromZigbee" => {
                let Some(endpoint) = device.get_endpoint(endpoint_id) else {
                    results.push(json!({"id": id, "kind": kind, "error": "endpoint missing"}));
                    continue;
                };
                let data = ConvertData {
                    r#type: case["msg"]["type"]
                        .as_str()
                        .unwrap_or("attributeReport")
                        .to_owned(),
                    device: Arc::clone(&device),
                    endpoint,
                    cluster: case["msg"]["cluster"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                    data: case["msg"]["data"].clone(),
                    group_id: case["msg"]["groupID"].as_u64().map(|value| value as u16),
                    linkquality: case["msg"]["linkquality"].as_u64().unwrap_or(100) as u8,
                    meta: case["msg"]["meta"].clone(),
                };
                let meta = ConvertMeta {
                    device: Arc::clone(&device),
                    state: case["state"].clone(),
                    device_exposes_changed: Arc::new(|| {}),
                };
                dispatcher
                    .from_zigbee(
                        &source,
                        &model,
                        &prepared.locator,
                        data,
                        Arc::clone(&publish),
                        case["options"].clone(),
                        meta,
                    )
                    .await
                    .map(|(value, _)| json!({"result": value}))
            }
            "set" | "get" => {
                let Some(endpoint) = device.get_endpoint(endpoint_id) else {
                    results.push(json!({"id": id, "kind": kind, "error": "endpoint missing"}));
                    continue;
                };
                let meta = ToMeta {
                    endpoint_name: case["endpointName"].as_str().map(str::to_owned),
                    options: case["options"].clone(),
                    message: case["message"].clone(),
                    device: Some(Arc::clone(&device)),
                    members_state: Value::Null,
                    state: case["state"].clone(),
                    mapped: prepared.definition.clone(),
                    publish: Some(Arc::clone(&publish)),
                    device_exposes_changed: Some(Arc::new(|| {})),
                };
                dispatcher
                    .to_zigbee(
                        &source,
                        &model,
                        &prepared.locator,
                        &kind,
                        ToTarget::Endpoint(endpoint),
                        case["key"].as_str().unwrap_or_default().to_owned(),
                        case["value"].clone(),
                        meta,
                    )
                    .await
                    .map(|(result, _)| match result.state {
                        Some(state) if !state.is_null() => json!({"result": {"state": state}}),
                        _ => json!({"result": null}),
                    })
            }
            "configure" => dispatcher
                .configure(&source, &model, &prepared.locator, Arc::clone(&device))
                .await
                .map(|_| json!({"result": null})),
            "onEvent" => {
                let base = OnEventBaseData {
                    device: Arc::clone(&device),
                    state: case["state"].clone(),
                    options: case["options"].clone(),
                    device_exposes_changed: Arc::new(|| {}),
                };
                let event = match case["eventType"].as_str().unwrap_or("deviceAnnounce") {
                    "start" => OnEventEvent::Start(base),
                    "deviceJoined" => OnEventEvent::DeviceJoined(base),
                    "deviceAnnounce" => OnEventEvent::DeviceAnnounce(base),
                    "deviceNetworkAddressChanged" => {
                        OnEventEvent::DeviceNetworkAddressChanged(base)
                    }
                    "deviceInterview" => OnEventEvent::DeviceInterview {
                        data: base,
                        status: case["status"].as_str().unwrap_or("successful").to_owned(),
                    },
                    "deviceOptionsChanged" => OnEventEvent::DeviceOptionsChanged {
                        data: base,
                        from: case["from"].clone(),
                        to: case["to"].clone(),
                    },
                    "stop" => OnEventEvent::Stop {
                        ieee_addr: ieee.clone(),
                    },
                    other => {
                        results.push(json!({"id": id, "kind": kind, "error": format!("unsupported eventType {other}")}));
                        continue;
                    }
                };
                dispatcher
                    .on_event(
                        &source,
                        &model,
                        &prepared.locator,
                        Arc::clone(&device),
                        event,
                    )
                    .await
                    .map(|_| json!({"result": null}))
            }
            other => Err(format!("unsupported case kind {other}")),
        };
        let calls = transport.calls()[calls_before..].to_vec();
        let calls = calls
            .into_iter()
            .map(|mut call| {
                if let Some(object) = call.as_object_mut() {
                    object.remove("device");
                    object.remove("jobId");
                    object.remove("generation");
                    if object.get("options").is_none_or(Value::is_null) {
                        object.insert("options".to_owned(), json!({}));
                    }
                }
                call
            })
            .collect::<Vec<_>>();
        match outcome {
            Ok(mut value) => {
                if trace {
                    let payload = value["result"].clone();
                    if !payload.is_null() {
                        z2m_rs::util::hil_evidence::decoded(
                            &ieee,
                            &prepared.metadata.model,
                            case["msg"]["cluster"].as_str().unwrap_or(kind.as_str()),
                            &payload,
                        );
                        z2m_rs::util::hil_evidence::publish(
                            &ieee,
                            &prepared.metadata.model,
                            &payload,
                        );
                    }
                }
                if effective_kind == "fromZigbee" && !value["result"].is_null() {
                    value["published"] = json!([value["result"].clone()]);
                } else {
                    value["published"] = json!(published.lock().unwrap().clone());
                }
                value["calls"] = json!(calls);
                value["timers"] = json!([]);
                value["id"] = json!(id);
                value["kind"] = json!(kind);
                value["definition"] = json!({
                    "file": prepared.locator.file,
                    "index": prepared.locator.index,
                    "source": prepared.source,
                    "model": prepared.metadata.model,
                    "vendor": prepared.metadata.vendor,
                    "whiteLabel": dispatcher.is_white_label(&device),
                });
                value["error"] = Value::Null;
                results.push(value);
            }
            Err(error) => results.push(json!({"id": id, "kind": kind, "error": error})),
        }
    }

    write_mem_sample(&mut mem_writer, total_cases, "final", &dispatcher);
    let output = json!({
        "format": "z2m-rs-differential-rust/1",
        "fixture": fixture_path.display().to_string(),
        "upstream": {
            "zigbee2mqtt": "2.14.4",
            "zigbee2mqttCommit": "11eb3b11ecf942e1668ffefa250dc039734e30c6",
            "zigbeeHerdsman": "11.3.0",
            "converters": "26.139.0",
        },
        "cases": results,
        "errors": results.iter().filter(|entry| !entry["error"].is_null()).count(),
        "skipped": results.iter().filter(|entry| entry["skipped"].as_bool() == Some(true)).count(),
    });
    let text = format!("{}\n", serde_json::to_string_pretty(&output).unwrap());
    if out_path == "-" {
        println!("{text}");
    } else {
        std::fs::write(&out_path, text).expect("write result");
    }
    let _ = std::fs::remove_dir_all(&work);
}
