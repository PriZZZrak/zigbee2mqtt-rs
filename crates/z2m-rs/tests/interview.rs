//! Converter-facing `device.interview()` coverage.
//!
//! The interview host operation must run off the serial converter host loop
//! and off the converter worker, resolve only after the bridge lane finishes,
//! and return an explicit timeout error. The Yandex announce workaround binds
//! output `genOnOff` endpoints after the interview; the Sunricher configure
//! workaround re-interviews after a model-ID change.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::sync::{Notify, Semaphore};

use zigbee_apiarist::controller::database::{Database, DeviceType};
use zigbee_apiarist::controller::model::device::{Device as ZhDevice, InterviewState};
use zigbee_apiarist::controller::model::entity::inject_database;
use zigbee_apiarist::controller::model::test_support::serial;

use z2m_rs::converter::{
    ConverterDispatcher, ConverterTransport, DispatcherConfig, OfflineMockTransport,
    TransportFuture,
};
use zigbee_converters::{OnEventBaseData, OnEventEvent};

const INTERVIEW: &str = "0x0017880104e45531";
const PLAIN: &str = "0x0017880104e45532";
const ANNOUNCE: &str = "0x0017880104e45533";
const SUNRICHER: &str = "0x0017880104e45534";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture_js() -> &'static str {
    r#"
exports.definitions = [
  {
    model: "INTERVIEW-TEST", vendor: "test", description: "interview",
    zigbeeModel: ["INTERVIEW-TEST"], exposes: [], fromZigbee: [], toZigbee: [],
    configure: async function (device) { await device.interview(true); },
  },
  {
    model: "PLAIN-TEST", vendor: "test", description: "plain",
    zigbeeModel: ["PLAIN-TEST"], exposes: [], fromZigbee: [], toZigbee: [],
    configure: async function (device) {
      await device.getEndpoint(1).read("genOnOff", ["onOff"]);
    },
  },
  {
    model: "ANNOUNCE-TEST", vendor: "test", description: "announce",
    zigbeeModel: ["ANNOUNCE-TEST"], exposes: [], fromZigbee: [], toZigbee: [],
    onEvent: async function (event) {
      if (event.type !== "deviceAnnounce") return;
      await event.data.device.interview(true);
      for (const endpoint of event.data.device.endpoints) {
        if (endpoint.supportsOutputCluster("genOnOff")) {
          await endpoint.bind("genOnOff", 1);
        }
      }
    },
  },
  {
    model: "SUNRICHER-TEST", vendor: "test", description: "sunricher",
    zigbeeModel: ["SUNRICHER-TEST"], exposes: [], fromZigbee: [], toZigbee: [],
    configure: async function (device) {
      const endpoint = device.getEndpoint(1);
      const oldModel = device.modelID;
      const result = await endpoint.read("genBasic", ["modelId"]);
      if (oldModel !== result.modelId) await device.interview();
    },
  },
];
"#
}

struct GateTransport {
    inner: Arc<OfflineMockTransport>,
    started: Arc<Notify>,
    release: Arc<Semaphore>,
    delay: Option<Duration>,
    calls: Arc<Mutex<Vec<Value>>>,
    active: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
}

impl ConverterTransport for GateTransport {
    fn execute(&self, request: &converter_runtime::HostRequest) -> TransportFuture {
        let interview = z2m_rs::converter::transport::is_interview_operation(&request.operation);
        let inner = Arc::clone(&self.inner);
        let request = request.clone();
        let started = Arc::clone(&self.started);
        let release = Arc::clone(&self.release);
        let delay = self.delay;
        let calls = Arc::clone(&self.calls);
        let active = Arc::clone(&self.active);
        let peak = Arc::clone(&self.peak);
        Box::pin(async move {
            calls.lock().unwrap().push(request.operation.clone());
            if interview {
                let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(now, Ordering::SeqCst);
                started.notify_waiters();
                match delay {
                    Some(delay) => tokio::time::sleep(delay).await,
                    None => {
                        let _ = release.acquire().await;
                    }
                }
                active.fetch_sub(1, Ordering::SeqCst);
            }
            inner.execute(&request).await
        })
    }
}

struct Rig {
    dispatcher: Arc<ConverterDispatcher>,
    devices: Vec<Arc<ZhDevice>>,
    prepared: Vec<z2m_rs::converter::PreparedDefinition>,
    calls: Arc<Mutex<Vec<Value>>>,
    release: Arc<Semaphore>,
    started: Arc<Notify>,
    peak: Arc<AtomicUsize>,
    work: PathBuf,
}

async fn rig(
    models: &[(&str, &str, Vec<u16>, Vec<u16>)],
    delay: Option<Duration>,
    cfg: impl Fn(&mut DispatcherConfig),
) -> Option<Rig> {
    let package = root().join(".upstream/zigbee2mqtt/node_modules/zigbee-herdsman-converters");
    let herdsman = root().join(".upstream/zigbee2mqtt/node_modules/zigbee-herdsman");
    if !package.is_dir() || !herdsman.is_dir() {
        return None;
    }
    let work = std::env::temp_dir().join(format!(
        "z2m-interview-{}-{}",
        std::process::id(),
        models.len()
    ));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();

    inject_database(Arc::new(Mutex::new(Database::open(work.join("db")))));
    ZhDevice::reset_cache();
    ZhDevice::create(
        DeviceType::Coordinator,
        "0x00124b0024c16b96",
        0,
        None,
        None,
        None,
        None,
        InterviewState::Successful,
        None,
    )
    .unwrap();

    let mut devices = Vec::new();
    for (ieee, model, inputs, outputs) in models {
        let zh = ZhDevice::create(
            DeviceType::Router,
            ieee,
            0x2000 + devices.len() as u16,
            Some(4476),
            Some("test".to_owned()),
            None,
            Some((*model).to_owned()),
            InterviewState::Successful,
            None,
        )
        .unwrap();
        let endpoint = zh.create_endpoint(1).unwrap();
        *endpoint.input_clusters.lock().unwrap() = inputs.clone();
        *endpoint.output_clusters.lock().unwrap() = outputs.clone();
        devices.push(zh);
    }

    let external = work.join("interview.js");
    std::fs::write(&external, fixture_js()).unwrap();

    let gate = Arc::new(GateTransport {
        inner: Arc::new(OfflineMockTransport::new()),
        started: Arc::new(Notify::new()),
        release: Arc::new(Semaphore::new(0)),
        delay,
        calls: Arc::new(Mutex::new(Vec::new())),
        active: Arc::new(AtomicUsize::new(0)),
        peak: Arc::new(AtomicUsize::new(0)),
    });
    let transport: Arc<dyn ConverterTransport> = gate.clone();
    let calls = Arc::clone(&gate.calls);
    let release = Arc::clone(&gate.release);
    let started = Arc::clone(&gate.started);
    let peak = Arc::clone(&gate.peak);

    let mut config = DispatcherConfig::new(&package, &herdsman);
    config.runtime.external_path = external;
    config.runtime.max_concurrent_jobs = 4;
    config.runtime.job_timeout = Duration::from_secs(5);
    config.runtime.host_timeout = Duration::from_secs(1);
    config.runtime.interview_host_timeout = Duration::from_secs(5);
    cfg(&mut config);
    let dispatcher = ConverterDispatcher::start(config, transport).await.unwrap();

    let mut prepared = Vec::new();
    for device in &devices {
        prepared.push(dispatcher.prepare(device).await.unwrap());
    }
    Some(Rig {
        dispatcher,
        devices,
        prepared,
        calls,
        release,
        started,
        peak,
        work,
    })
}

#[tokio::test]
async fn interview_is_off_the_host_loop_and_worker() {
    let _guard = serial();
    let Some(rig) = rig(
        &[
            (INTERVIEW, "INTERVIEW-TEST", vec![0, 6], vec![]),
            (PLAIN, "PLAIN-TEST", vec![0, 6], vec![]),
        ],
        None,
        |_| {},
    )
    .await
    else {
        return;
    };
    let first = {
        let dispatcher = Arc::clone(&rig.dispatcher);
        let source = rig.prepared[0].source.clone();
        let model = rig.prepared[0].lookup_model.clone();
        let locator = rig.prepared[0].locator.clone();
        let device = rig.devices[0].clone();
        tokio::spawn(async move {
            dispatcher
                .configure(&source, &model, &locator, device)
                .await
        })
    };
    // Wait until the interview request has reached the host transport.
    tokio::time::timeout(Duration::from_secs(3), rig.started.notified())
        .await
        .expect("interview did not start");

    let started = Instant::now();
    rig.dispatcher
        .configure(
            &rig.prepared[1].source,
            &rig.prepared[1].lookup_model,
            &rig.prepared[1].locator,
            rig.devices[1].clone(),
        )
        .await
        .expect("report/configure while interviewing");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "plain configure waited for the interview: {:?}",
        started.elapsed()
    );

    rig.release.add_permits(1);
    first
        .await
        .unwrap()
        .expect("interview configure must complete");
    assert_eq!(rig.peak.load(Ordering::SeqCst), 1, "lane must serialize");
    assert!(
        rig.calls
            .lock()
            .unwrap()
            .iter()
            .any(|call| call["op"] == "interview")
    );
    rig.dispatcher.shutdown().await;
    let _ = std::fs::remove_dir_all(&rig.work);
}

#[tokio::test]
async fn interview_timeout_is_explicit() {
    let _guard = serial();
    let Some(rig) = rig(
        &[(INTERVIEW, "INTERVIEW-TEST", vec![0, 6], vec![])],
        Some(Duration::from_millis(500)),
        |config| config.runtime.interview_host_timeout = Duration::from_millis(100),
    )
    .await
    else {
        return;
    };
    let started = Instant::now();
    let error = rig
        .dispatcher
        .configure(
            &rig.prepared[0].source,
            &rig.prepared[0].lookup_model,
            &rig.prepared[0].locator,
            rig.devices[0].clone(),
        )
        .await
        .expect_err("timeout must fail the configure");
    assert!(error.contains("timeout"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(3));
    tokio::time::sleep(Duration::from_millis(550)).await;
    rig.dispatcher.shutdown().await;
    let _ = std::fs::remove_dir_all(&rig.work);
}

#[tokio::test]
async fn device_announce_interviews_then_binds_output_clusters() {
    let _guard = serial();
    let Some(rig) = rig(
        &[(ANNOUNCE, "ANNOUNCE-TEST", vec![0, 6], vec![6])],
        None,
        |_| {},
    )
    .await
    else {
        return;
    };
    let device = rig.devices[0].clone();
    let event = OnEventEvent::DeviceAnnounce(OnEventBaseData {
        device: device.clone(),
        state: json!({}),
        options: json!({}),
        device_exposes_changed: Arc::new(|| {}),
    });
    let handle = {
        let dispatcher = Arc::clone(&rig.dispatcher);
        let source = rig.prepared[0].source.clone();
        let model = rig.prepared[0].lookup_model.clone();
        let locator = rig.prepared[0].locator.clone();
        let device = device.clone();
        tokio::spawn(async move {
            dispatcher
                .on_event(&source, &model, &locator, device, event)
                .await
        })
    };
    tokio::time::timeout(Duration::from_secs(3), rig.started.notified())
        .await
        .expect("announce interview did not start");
    rig.release.add_permits(1);
    handle.await.unwrap().expect("announce handler");
    let calls = rig.calls.lock().unwrap().clone();
    let interview = calls.iter().position(|call| call["op"] == "interview");
    let bind = calls.iter().position(|call| {
        call["op"] == "bind" && call["cluster"] == "genOnOff" && call["endpoint"] == 1
    });
    assert!(interview.is_some(), "no interview call: {calls:?}");
    assert!(bind.is_some(), "no output-cluster bind call: {calls:?}");
    assert!(interview < bind, "bind must follow the interview");
    rig.dispatcher.shutdown().await;
    let _ = std::fs::remove_dir_all(&rig.work);
}

#[tokio::test]
async fn sunricher_model_change_reinterviews() {
    let _guard = serial();
    let Some(rig) = rig(
        &[(SUNRICHER, "SUNRICHER-TEST", vec![0, 6], vec![])],
        None,
        |_| {},
    )
    .await
    else {
        return;
    };
    // The fixture read returns a different modelId, like the Sunricher
    // mode-change configure path.
    let handle = {
        let dispatcher = Arc::clone(&rig.dispatcher);
        let source = rig.prepared[0].source.clone();
        let model = rig.prepared[0].lookup_model.clone();
        let locator = rig.prepared[0].locator.clone();
        let device = rig.devices[0].clone();
        tokio::spawn(async move {
            dispatcher
                .configure(&source, &model, &locator, device)
                .await
        })
    };
    tokio::time::timeout(Duration::from_secs(3), rig.started.notified())
        .await
        .expect("model-change interview did not start");
    rig.release.add_permits(1);
    handle.await.unwrap().expect("configure");
    assert!(
        rig.calls
            .lock()
            .unwrap()
            .iter()
            .any(|call| call["op"] == "interview")
    );
    rig.dispatcher.shutdown().await;
    let _ = std::fs::remove_dir_all(&rig.work);
}

#[tokio::test]
async fn interview_exceeding_job_timeout_completes() {
    let _guard = serial();
    let Some(rig) = rig(
        &[(INTERVIEW, "INTERVIEW-TEST", vec![0, 6], vec![])],
        Some(Duration::from_millis(300)),
        |config| {
            config.runtime.job_timeout = Duration::from_millis(100);
            config.runtime.interview_host_timeout = Duration::from_secs(2);
        },
    )
    .await
    else {
        return;
    };
    rig.dispatcher
        .configure(
            &rig.prepared[0].source,
            &rig.prepared[0].lookup_model,
            &rig.prepared[0].locator,
            rig.devices[0].clone(),
        )
        .await
        .expect("host wait must not consume the JS job timeout");
    rig.dispatcher.shutdown().await;
    let _ = std::fs::remove_dir_all(&rig.work);
}
