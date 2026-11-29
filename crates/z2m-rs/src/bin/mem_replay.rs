// MEM-001 replay probe.
//
// Replays recorded HIL-profile messages in one process and samples process
// RSS/VmSize, JS heap, GC, pending jobs, timers and queue gauges at fixed
// checkpoints. It uses a silent transport (no call log) so the probe itself
// does not grow. No MQTT broker, coordinator or hardware is contacted.

use std::alloc::{GlobalAlloc, Layout, System};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use converter_artifact::{
    read_database, CacheConfig, FetchError, LazyConfig, ModuleFetcher, ModuleRecord,
};
use serde_json::{json, Value};
use zigbee_apiarist::controller::database::{Database, DeviceType};
use zigbee_apiarist::controller::model::device::{Device as ZhDevice, InterviewState};
use zigbee_apiarist::controller::model::entity::inject_database;
use zigbee_converters::{ConvertData, ConvertMeta};

use z2m_rs::converter::{ConverterDispatcher, DispatcherConfig, OfflineMockTransport};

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

fn mem() -> (u64, u64) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let mut rss = 0;
    let mut vm = 0;
    for line in status.lines() {
        if let Some(value) = line.strip_prefix("VmRSS:") {
            rss = value
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        } else if let Some(value) = line.strip_prefix("VmSize:") {
            vm = value
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        }
    }
    (rss, vm)
}

fn smaps() -> (u64, u64, u64, u64) {
    let rollup = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
    let mut rss = 0;
    let mut anon = 0;
    let mut dirty = 0;
    for line in rollup.lines() {
        if let Some(value) = line.strip_prefix("Rss:") {
            rss = value
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        } else if let Some(value) = line.strip_prefix("Anonymous:") {
            anon = value
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        } else if let Some(value) = line.strip_prefix("Private_Dirty:") {
            dirty = value
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        }
    }
    let smaps = std::fs::read_to_string("/proc/self/smaps").unwrap_or_default();
    let mut heap = 0;
    let mut waiting = false;
    for line in smaps.lines() {
        if line.contains("[heap]") {
            waiting = true;
        } else if waiting && line.starts_with("Size:") {
            heap = line
                .split_whitespace()
                .nth(1)
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            waiting = false;
        }
    }
    (rss, anon, dirty, heap)
}

fn sample(
    out: &mut std::fs::File,
    dispatcher: Option<&Arc<ConverterDispatcher>>,
    phase: &str,
    pass: u32,
    iteration: u64,
    elapsed: Duration,
    last_job: Option<&converter_runtime::JobMetrics>,
) {
    let (rss, vm) = mem();
    let (smaps_rss, anon, dirty, heap_region) = smaps();
    let snapshot = dispatcher.and_then(|dispatcher| dispatcher.runtime_snapshot());
    let value = json!({
        "phase": phase,
        "pass": pass,
        "iteration": iteration,
        "elapsed_ms": elapsed.as_secs_f64() * 1000.0,
        "rss_kb": rss,
        "vm_kb": vm,
        "smaps_rss_kb": smaps_rss,
        "anonymous_kb": anon,
        "private_dirty_kb": dirty,
        "heap_region_kb": heap_region,
        "rust_alloc_live_bytes": ALLOC_LIVE.load(Ordering::Relaxed),
        "rust_alloc_peak_bytes": ALLOC_PEAK.load(Ordering::Relaxed),
        "js_heap_live_bytes": snapshot.as_ref().map(|s| s.heap_live_bytes).or_else(|| last_job.map(|m| m.heap_live_bytes)),
        "js_heap_peak_bytes": snapshot.as_ref().map(|s| s.heap_live_peak_bytes),
        "gc_collections": snapshot.as_ref().map(|s| s.gc_collections).or_else(|| last_job.map(|m| m.gc_collections)),
        "gc_max_pause_ms": snapshot.as_ref().map(|s| s.gc_max_pause_ms).or_else(|| last_job.map(|m| m.gc_max_pause_ms)),
        "admission_total": snapshot.as_ref().map(|s| s.admission_total),
        "pending_jobs": snapshot.as_ref().map(|s| s.pending_jobs),
        "running_jobs": snapshot.as_ref().map(|s| s.running_jobs),
        "waiting_jobs": snapshot.as_ref().map(|s| s.waiting_jobs),
        "active_timers": snapshot.as_ref().map(|s| s.active_timers),
        "submitted": snapshot.as_ref().map(|s| s.submitted),
        "completed": snapshot.as_ref().map(|s| s.completed),
        "failed": snapshot.as_ref().map(|s| s.failed),
        "host_timeouts": snapshot.as_ref().map(|s| s.host_timeouts),
        "host_request_backpressure": snapshot.as_ref().map(|s| s.host_request_backpressure),
        "response_backpressure": snapshot.as_ref().map(|s| s.response_backpressure),
    });
    writeln!(out, "{value}").ok();
    println!("{value}");
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let artifact = PathBuf::from(arg("--artifact", ".upstream/converter-artifact"));
    let database = PathBuf::from(arg(
        "--database",
        "crates/z2m-rs/tests/fixtures/hil-profile/database.db",
    ));
    let external = PathBuf::from(arg(
        "--external",
        "tools/bench/fixtures/external/L101Ze_z2m.js",
    ));
    let iterations: u64 = arg("--iterations", "100000").parse().expect("iterations");
    let passes: u32 = arg("--passes", "2").parse().expect("passes");
    let out_path = PathBuf::from(arg("--out", "target/mem-001/replay.jsonl"));
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    let mut out = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&out_path)
        .expect("output");
    let checkpoints: Vec<u64> = vec![2_000, 10_000, 30_000, 60_000, 100_000];

    let work = std::env::temp_dir().join(format!("z2m-mem-replay-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let start = Instant::now();
    sample(
        &mut out,
        None,
        "startup_before",
        0,
        0,
        start.elapsed(),
        None,
    );

    let transport = Arc::new(OfflineMockTransport::silent());
    let config = DispatcherConfig::new(
        &artifact,
        PathBuf::from(".upstream/zigbee2mqtt/node_modules/zigbee-herdsman"),
    );
    // Reuse the same lazy setup as the bridge: the artifact index plus the
    // external Lytko definition, without network or coordinator access.
    let mut config = config;
    config.runtime.external_path = external;
    let dispatcher = ConverterDispatcher::start_lazy(
        config,
        transport,
        LazyConfig {
            artifact_dir: artifact.clone(),
            cache: CacheConfig::new(work.join("cache")),
            host_abi: 1,
            engine: "quickjs-oxide".to_owned(),
            engine_version: "0.5.0".to_owned(),
        },
        database.clone(),
        Arc::new(Source { dir: artifact }),
        work.join("runtime"),
        true,
    )
    .await
    .expect("start lazy dispatcher");
    sample(
        &mut out,
        Some(&dispatcher),
        "startup_after",
        0,
        0,
        start.elapsed(),
        None,
    );

    inject_database(Arc::new(std::sync::Mutex::new(Database::open(
        work.join("probe.db"),
    ))));
    ZhDevice::reset_cache();
    let records = read_database(&database).expect("database");
    let mut sensor = None;
    let mut lytko = None;
    for (index, record) in records.iter().enumerate() {
        let zh = ZhDevice::create(
            match record.r#type.as_deref() {
                Some("Router") => DeviceType::Router,
                _ => DeviceType::EndDevice,
            },
            &record.ieee_addr,
            0x4000 + index as u16,
            record.manufacturer_id.map(|id| id as u16),
            record.manufacturer_name.clone(),
            record.power_source.clone(),
            record.model_id.clone(),
            InterviewState::Successful,
            None,
        )
        .expect("device");
        for endpoint in &record.endpoints {
            if let Some(id) = endpoint.id {
                let _ = zh.create_endpoint(id);
            }
        }
        let prepared = dispatcher.prepare(&zh).await.expect("prepare");
        let entry = (zh, prepared);
        if record.model_id.as_deref() == Some("TS0601") {
            sensor = Some(entry);
        } else if record.model_id.as_deref() == Some("L101Ze.v2") {
            lytko = Some(entry);
        }
    }
    let (sensor_device, sensor_prepared) = sensor.expect("sensor");
    let (lytko_device, lytko_prepared) = lytko.expect("lytko");
    sample(
        &mut out,
        Some(&dispatcher),
        "prepare",
        0,
        0,
        start.elapsed(),
        None,
    );

    let dp = json!({
        "dpValues": [
            {"dp": 1, "datatype": 2, "data": [0, 0, 0, 254]},
            {"dp": 2, "datatype": 2, "data": [0, 0, 0, 33]},
            {"dp": 4, "datatype": 2, "data": [0, 0, 0, 35]}
        ]
    });
    let attrs = json!({
        "localTemp": 2887,
        "occupiedHeatingSetpoint": 2800,
        "systemMode": 0,
        "runningState": 0
    });

    for pass in 1..=passes {
        let pass_start = Instant::now();
        let mut last_metrics = None;
        for iteration in 1..=iterations {
            let (device, prepared, cluster, data) = if iteration % 2 == 0 {
                (
                    &lytko_device,
                    &lytko_prepared,
                    "hvacThermostat",
                    attrs.clone(),
                )
            } else {
                (
                    &sensor_device,
                    &sensor_prepared,
                    "manuSpecificTuya",
                    dp.clone(),
                )
            };
            let endpoint = device.get_endpoint(1).unwrap();
            let convert = ConvertData {
                r#type: if cluster == "hvacThermostat" {
                    "attributeReport".to_owned()
                } else {
                    "commandDataReport".to_owned()
                },
                device: device.clone(),
                endpoint,
                cluster: cluster.to_owned(),
                data,
                group_id: None,
                linkquality: 163,
                meta: json!({}),
            };
            let meta = ConvertMeta {
                device: device.clone(),
                state: json!({}),
                device_exposes_changed: Arc::new(|| {}),
            };
            let result = dispatcher
                .from_zigbee(
                    &prepared.source,
                    &prepared.lookup_model,
                    &prepared.locator,
                    convert,
                    Arc::new(|_| Box::pin(async {})),
                    json!({}),
                    meta,
                )
                .await;
            if let Ok((_, metrics)) = result {
                last_metrics = Some(metrics);
            } else if let Err(error) = result {
                eprintln!("iteration {iteration} failed: {error}");
                break;
            }
            if checkpoints.contains(&iteration) {
                sample(
                    &mut out,
                    Some(&dispatcher),
                    "replay",
                    pass,
                    iteration,
                    pass_start.elapsed(),
                    last_metrics.as_ref(),
                );
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
        sample(
            &mut out,
            Some(&dispatcher),
            "idle",
            pass,
            iterations,
            pass_start.elapsed(),
            last_metrics.as_ref(),
        );
    }

    dispatcher.shutdown().await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    sample(
        &mut out,
        Some(&dispatcher),
        "shutdown",
        0,
        0,
        start.elapsed(),
        None,
    );
    let _ = std::fs::remove_dir_all(work);
}
