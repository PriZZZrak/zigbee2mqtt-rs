//! External converter lifecycle: multiple modules, deterministic duplicate
//! precedence, unsupported ESM, transactional save/remove and rollback.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use converter_artifact::{CacheConfig, FetchError, LazyConfig, ModuleFetcher, ModuleRecord};
use serde_json::json;
use zigbee_apiarist::controller::controller::{Controller, ControllerOptions};
use zigbee_apiarist::controller::database::{Database, DeviceType};
use zigbee_apiarist::controller::model::device::{Device as ZhDevice, InterviewState};
use zigbee_apiarist::controller::model::entity::inject_database;
use zigbee_apiarist::models::network_options::NetworkOptions;

use z2m_rs::converter::external;
use z2m_rs::converter::{ConverterDispatcher, DispatcherConfig};
use z2m_rs::event_bus::EventBus;
use z2m_rs::util::logger::Logger;
use z2m_rs::util::settings::Settings;
use z2m_rs::zigbee::Zigbee;
use zigbee_converters::{ConvertData, ConvertMeta};

struct Source {
    dir: PathBuf,
}
impl ModuleFetcher for Source {
    fn fetch(&self, module: &ModuleRecord) -> Result<Vec<u8>, FetchError> {
        std::fs::read(self.dir.join(&module.file)).map_err(|_| FetchError::NotFound)
    }
}

fn temp(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "z2m-external-{name}-{}-{}",
        std::process::id(),
        zigbee_apiarist::utils::datetime::now_ms()
    ));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn database(path: &Path) {
    let record = json!({"type":"EndDevice","ieeeAddr":"0x0017880104e45519","nwkAddr":1234,"manufId":4417,"manufName":"_TZE200_locansqn","powerSource":"Battery","modelId":"TS0601","epList":[1],"endpoints":{"1":{"profId":260,"epId":1,"devId":81,"inClusterList":[0,4,5,61184],"outClusterList":[25,10]}}});
    std::fs::write(path.join("database.db"), format!("{}\n", record)).unwrap();
}

async fn dispatcher(work: &Path, external_paths: Vec<PathBuf>) -> Arc<ConverterDispatcher> {
    let artifact = PathBuf::from(std::env::var("CONVERTER_ARTIFACT_DIR").unwrap());
    let mut config = DispatcherConfig::new(
        &artifact,
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.upstream/zigbee2mqtt/node_modules/zigbee-herdsman"),
    );
    config.runtime.external_roots = vec![work.join("external_converters")];
    config.runtime.external_paths = external_paths;
    let transport: Arc<dyn z2m_rs::converter::ConverterTransport> =
        Arc::new(z2m_rs::converter::OfflineMockTransport::new());
    ConverterDispatcher::start_lazy(
        config,
        transport,
        LazyConfig {
            artifact_dir: artifact.clone(),
            cache: CacheConfig::new(&work.join("cache")),
            host_abi: 1,
            engine: "quickjs-oxide".to_owned(),
            engine_version: "0.5.0".to_owned(),
        },
        work.join("database.db"),
        Arc::new(Source { dir: artifact }),
        work.join("runtime"),
        false,
    )
    .await
    .unwrap()
}

fn module(model: &str, vendor: &str) -> String {
    format!(
        r#"const fz = require("zigbee-herdsman-converters/converters/fromZigbee");
module.exports = [{{
  model: "{model}", vendor: "{vendor}", description: "external", zigbeeModel: ["{model}"],
  fromZigbee: [fz.on_off], toZigbee: [], exposes: [],
}}];"#
    )
}

fn device(model: &str) -> Arc<ZhDevice> {
    inject_database(Arc::new(std::sync::Mutex::new(Database::open(
        std::env::temp_dir().join(format!(
            "z2m-external-db-{}-{}.db",
            std::process::id(),
            zigbee_apiarist::utils::datetime::now_ms()
        )),
    ))));
    ZhDevice::reset_cache();
    let zh = ZhDevice::create(
        DeviceType::Router,
        "0x00124b0000000001",
        0x1234,
        Some(1),
        Some("Test".to_owned()),
        Some("Mains".to_owned()),
        Some(model.to_owned()),
        InterviewState::Successful,
        None,
    )
    .unwrap();
    zh.create_endpoint(1).unwrap();
    zh
}

#[tokio::test]
async fn multiple_modules_and_duplicate_precedence_match_load_order() {
    let Ok(_) = std::env::var("CONVERTER_ARTIFACT_DIR") else {
        return;
    };
    let _guard = zigbee_apiarist::controller::model::test_support::serial();
    let work = temp("multi");
    database(&work);
    let dir = work.join("external_converters");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.js"), module("DUP", "A")).unwrap();
    std::fs::write(dir.join("b.js"), module("DUP", "B")).unwrap();
    std::fs::write(dir.join("model.js"), module("ONLY", "C")).unwrap();
    let dispatcher = dispatcher(
        &work,
        vec![dir.join("a.js"), dir.join("b.js"), dir.join("model.js")],
    )
    .await;
    dispatcher
        .reload_external_modules(&[
            ("a.js".to_owned(), dir.join("a.js")),
            ("b.js".to_owned(), dir.join("b.js")),
            ("model.js".to_owned(), dir.join("model.js")),
        ])
        .await
        .unwrap();
    let dup = device("DUP");
    let prepared = dispatcher.prepare_external(&dup).await.unwrap().unwrap();
    assert_eq!(
        prepared.metadata.vendor, "B",
        "later filename wins, like addExternalDefinition unshift"
    );
    let only = device("ONLY");
    assert_eq!(
        dispatcher
            .prepare_external(&only)
            .await
            .unwrap()
            .unwrap()
            .metadata
            .model,
        "ONLY"
    );
    dispatcher.shutdown().await;
}

#[tokio::test]
async fn esm_and_invalid_reload_keep_previous_module_set() {
    let Ok(_) = std::env::var("CONVERTER_ARTIFACT_DIR") else {
        return;
    };
    let _guard = zigbee_apiarist::controller::model::test_support::serial();
    let work = temp("esm");
    database(&work);
    let dir = work.join("external_converters");
    std::fs::create_dir_all(&dir).unwrap();
    let good = dir.join("good.js");
    std::fs::write(&good, module("KEEP", "Good")).unwrap();
    let dispatcher = dispatcher(&work, vec![good.clone()]).await;
    dispatcher
        .reload_external_modules(&[("good.js".to_owned(), good.clone())])
        .await
        .unwrap();
    let bad = dir.join(".tmp-ed42d4f2-esm.mjs");
    std::fs::write(&bad, "export default {model: 'BAD'};").unwrap();
    let error = dispatcher
        .validate_external_module("esm.mjs", &bad)
        .await
        .unwrap_err();
    assert!(error.contains("unsupported ESM"), "{error}");
    let invalid = dir.join("invalid.js");
    std::fs::write(&invalid, "module.exports = {model:").unwrap();
    assert!(dispatcher
        .validate_external_module("invalid.js", &invalid)
        .await
        .is_err());
    // Validation did not activate anything.
    let keep = device("KEEP");
    assert_eq!(
        dispatcher
            .prepare_external(&keep)
            .await
            .unwrap()
            .unwrap()
            .metadata
            .model,
        "KEEP"
    );
    dispatcher.shutdown().await;
}

fn override_module(vendor: &str, throw_exposes: bool) -> String {
    format!(
        r#"module.exports = [{{
  model: "TS0601", vendor: "{vendor}", description: "override", zigbeeModel: ["TS0601"],
  fingerprint: [{{modelID: "TS0601", manufacturerName: "_TZE200_locansqn", priority: 100}}],
  fromZigbee: [{{cluster: "genOnOff", type: "attributeReport", convert: async function () {{ return {{vendor: "{vendor}"}}; }}}}],
  toZigbee: [],
  exposes: function () {{ {} return []; }},
}}];"#,
        if throw_exposes {
            "throw new Error('exposes boom');"
        } else {
            ""
        }
    )
}

fn hot_module(version: u32) -> String {
    format!(
        r#"module.exports = [{{
  model: "HOT", vendor: "Hot", description: "hot", zigbeeModel: ["HOT"],
  fromZigbee: [{{cluster: "genOnOff", type: "attributeReport", convert: async function () {{ return {{version: {version}}}; }}}}],
  toZigbee: [], exposes: [],
}}];"#
    )
}

fn hot_device() -> Arc<ZhDevice> {
    device("HOT")
}

#[tokio::test]
async fn hot_reload_during_reports_does_not_lose_messages() {
    let Ok(_) = std::env::var("CONVERTER_ARTIFACT_DIR") else {
        return;
    };
    let _guard = zigbee_apiarist::controller::model::test_support::serial();
    let work = temp("hot");
    database(&work);
    let dir = work.join("external_converters");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("hot.js"), hot_module(1)).unwrap();
    let dispatcher = dispatcher(&work, vec![dir.join("hot.js")]).await;
    dispatcher
        .reload_external_modules(&[("hot.js".to_owned(), dir.join("hot.js"))])
        .await
        .unwrap();
    let event_bus = Arc::new(std::sync::Mutex::new(EventBus::new()));
    let settings = Arc::new(std::sync::Mutex::new(Settings::new(json!({
        "advanced": {"enable_external_js": true}
    }))));
    let logger = Arc::new(std::sync::Mutex::new(Logger::new()));
    let zigbee = Zigbee::new(event_bus, settings, logger);
    zigbee.set_converter_dispatcher(dispatcher.clone());
    let zh = hot_device();
    let prepared = dispatcher.prepare_external(&zh).await.unwrap().unwrap();
    let data = || ConvertData {
        r#type: "attributeReport".to_owned(),
        device: zh.clone(),
        endpoint: zh.get_endpoint(1).unwrap(),
        cluster: "genOnOff".to_owned(),
        data: json!({"onOff": 1}),
        group_id: None,
        linkquality: 120,
        meta: json!({}),
    };
    let meta = || ConvertMeta {
        device: zh.clone(),
        state: json!({}),
        device_exposes_changed: Arc::new(|| {}),
    };
    let (first, _) = dispatcher
        .from_zigbee(
            &prepared.source,
            &prepared.lookup_model,
            &prepared.locator,
            data(),
            Arc::new(|_| Box::pin(async {})),
            json!({}),
            meta(),
        )
        .await
        .unwrap();
    assert_eq!(first.unwrap()["version"], 1);

    let updated = hot_module(2);
    let save = external::save(&zigbee, &work, "hot.js", &updated);
    let report = dispatcher.from_zigbee(
        &prepared.source,
        &prepared.lookup_model,
        &prepared.locator,
        data(),
        Arc::new(|_| Box::pin(async {})),
        json!({}),
        meta(),
    );
    let (saved, report) = tokio::join!(save, report);
    saved.unwrap();
    assert!(report.is_ok(), "in-flight report lost: {report:?}");

    let prepared = dispatcher.prepare_external(&zh).await.unwrap().unwrap();
    let (second, _) = dispatcher
        .from_zigbee(
            &prepared.source,
            &prepared.lookup_model,
            &prepared.locator,
            data(),
            Arc::new(|_| Box::pin(async {})),
            json!({}),
            meta(),
        )
        .await
        .unwrap();
    assert_eq!(second.unwrap()["version"], 2);
    dispatcher.shutdown().await;
}

#[tokio::test]
async fn failed_prepare_keeps_previous_registry_and_file() {
    let Ok(_) = std::env::var("CONVERTER_ARTIFACT_DIR") else {
        return;
    };
    let _guard = zigbee_apiarist::controller::model::test_support::serial();
    let work = temp("registry");
    database(&work);
    let dir = work.join("external_converters");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("override.js"), override_module("V1", false)).unwrap();
    let dispatcher = dispatcher(&work, vec![dir.join("override.js")]).await;
    dispatcher
        .reload_external_modules(&[("override.js".to_owned(), dir.join("override.js"))])
        .await
        .unwrap();

    inject_database(Arc::new(std::sync::Mutex::new(Database::open(
        work.join("probe.db"),
    ))));
    ZhDevice::reset_cache();
    let seeded = ZhDevice::create(
        DeviceType::EndDevice,
        "0x0017880104e45519",
        1234,
        Some(4417),
        Some("_TZE200_locansqn".to_owned()),
        Some("Battery".to_owned()),
        Some("TS0601".to_owned()),
        InterviewState::Successful,
        None,
    )
    .unwrap();
    seeded.create_endpoint(1).unwrap();
    let event_bus = Arc::new(std::sync::Mutex::new(EventBus::new()));
    let settings = Arc::new(std::sync::Mutex::new(Settings::from_config(json!({
        "mqtt": {"server": "localhost"},
        "devices": {"0x0017880104e45519": {"friendly_name": "test"}},
        "advanced": {"enable_external_js": true, "log_level": "info"}
    }))));
    let logger = Arc::new(std::sync::Mutex::new(Logger::new()));
    let controller = Arc::new(
        Controller::new(ControllerOptions {
            network: NetworkOptions {
                pan_id: 0x1a62,
                extended_pan_id: vec![0xdd; 8],
                channel_list: vec![11],
                network_key: vec![1, 3, 5, 7, 9, 11, 13, 15, 0, 2, 4, 6, 8, 10, 12, 13],
                network_key_distribute: true,
                has_default_extended_pan_id: false,
            },
            transport: json!({}),
            database_path: work.join("database.db").display().to_string(),
            database_backup_path: None,
            backup_path: None,
            adapter: json!({}),
            accept_joining_device_handler: None,
        })
        .unwrap(),
    );
    let zigbee = Zigbee::with_controller(controller, event_bus, settings, logger);
    zigbee.set_converter_dispatcher(dispatcher.clone());
    let device = zigbee.resolve_device("0x0017880104e45519").unwrap();
    dispatcher.prepare_and_register(&zigbee).await;
    let vendor = device
        .definition()
        .map(|definition| definition.vendor.clone())
        .unwrap_or_default();
    assert_eq!(vendor, "V1");

    let invalid = override_module("V2", true);
    let error = external::save(&zigbee, &work, "override.js", &invalid)
        .await
        .unwrap_err();
    assert!(!error.is_empty());
    device.resolve_definition(true);
    assert_eq!(
        device
            .definition()
            .map(|definition| definition.vendor.clone()),
        Some("V1".to_owned()),
        "failed prepare must keep the previous registry"
    );
    let file = std::fs::read_to_string(dir.join("override.js")).unwrap();
    assert!(
        file.contains("V1"),
        "failed prepare must keep the previous file"
    );

    // The previous JS worker and registry must still execute the old converter,
    // not merely leave the file on disk.
    let prepared = dispatcher
        .prepare_external(&device.zh)
        .await
        .unwrap()
        .unwrap();
    let data = ConvertData {
        r#type: "attributeReport".to_owned(),
        device: device.zh.clone(),
        endpoint: device.zh.get_endpoint(1).unwrap(),
        cluster: "genOnOff".to_owned(),
        data: json!({"onOff": 1}),
        group_id: None,
        linkquality: 120,
        meta: json!({}),
    };
    let meta = ConvertMeta {
        device: device.zh.clone(),
        state: json!({}),
        device_exposes_changed: Arc::new(|| {}),
    };
    let (converted, _) = dispatcher
        .from_zigbee(
            &prepared.source,
            &prepared.lookup_model,
            &prepared.locator,
            data,
            Arc::new(|_| Box::pin(async {})),
            json!({}),
            meta,
        )
        .await
        .unwrap();
    assert_eq!(converted.unwrap()["vendor"], "V1");
    dispatcher.shutdown().await;
}

#[tokio::test]
async fn concurrent_save_and_remove_are_serialized() {
    let Ok(_) = std::env::var("CONVERTER_ARTIFACT_DIR") else {
        return;
    };
    let _guard = zigbee_apiarist::controller::model::test_support::serial();
    let work = temp("concurrent");
    database(&work);
    let dir = work.join("external_converters");
    std::fs::create_dir_all(&dir).unwrap();
    let dispatcher = dispatcher(&work, Vec::new()).await;
    let event_bus = Arc::new(std::sync::Mutex::new(EventBus::new()));
    let settings = Arc::new(std::sync::Mutex::new(Settings::new(json!({
        "advanced": {"enable_external_js": true}
    }))));
    let logger = Arc::new(std::sync::Mutex::new(Logger::new()));
    let zigbee = Zigbee::new(event_bus, settings, logger);
    zigbee.set_converter_dispatcher(dispatcher.clone());

    let first = module("CONCURRENT_A", "A");
    let second = module("CONCURRENT_B", "B");
    let (a, b) = tokio::join!(
        external::save(&zigbee, &work, "a.js", &first),
        external::save(&zigbee, &work, "b.js", &second),
    );
    a.unwrap();
    b.unwrap();
    let modules = external::list_modules(&work).unwrap();
    assert_eq!(
        modules
            .iter()
            .map(|module| module.name.as_str())
            .collect::<Vec<_>>(),
        vec!["a.js", "b.js"]
    );
    assert_eq!(
        dispatcher
            .prepare_external(&device("CONCURRENT_A"))
            .await
            .unwrap()
            .unwrap()
            .metadata
            .vendor,
        "A"
    );
    assert_eq!(
        dispatcher
            .prepare_external(&device("CONCURRENT_B"))
            .await
            .unwrap()
            .unwrap()
            .metadata
            .vendor,
        "B"
    );

    let (a, b) = tokio::join!(
        external::remove(&zigbee, &work, "a.js"),
        external::remove(&zigbee, &work, "b.js"),
    );
    a.unwrap();
    b.unwrap();
    assert!(external::list_modules(&work).unwrap().is_empty());
    dispatcher.shutdown().await;
}

#[tokio::test]
async fn saved_converter_reloads_after_restart() {
    let Ok(_) = std::env::var("CONVERTER_ARTIFACT_DIR") else {
        return;
    };
    let _guard = zigbee_apiarist::controller::model::test_support::serial();
    let work = temp("restart");
    database(&work);
    let dir = work.join("external_converters");
    std::fs::create_dir_all(&dir).unwrap();
    let first = dispatcher(&work, Vec::new()).await;
    let event_bus = Arc::new(std::sync::Mutex::new(EventBus::new()));
    let settings = Arc::new(std::sync::Mutex::new(Settings::new(json!({
        "advanced": {"enable_external_js": true}
    }))));
    let logger = Arc::new(std::sync::Mutex::new(Logger::new()));
    let zigbee = Zigbee::new(event_bus, settings, logger);
    zigbee.set_converter_dispatcher(first.clone());
    external::save(&zigbee, &work, "restart.js", &module("RESTART", "Restart"))
        .await
        .unwrap();
    first.shutdown().await;

    let modules = external::list_modules(&work).unwrap();
    assert_eq!(modules.len(), 1);
    let restarted = dispatcher(
        &work,
        modules.iter().map(|module| module.path.clone()).collect(),
    )
    .await;
    restarted
        .reload_external_modules(
            &modules
                .iter()
                .map(|module| (module.name.clone(), module.path.clone()))
                .collect::<Vec<_>>(),
        )
        .await
        .unwrap();
    assert_eq!(
        restarted
            .prepare_external(&device("RESTART"))
            .await
            .unwrap()
            .unwrap()
            .metadata
            .vendor,
        "Restart"
    );
    restarted.shutdown().await;
}

#[tokio::test]
async fn transactional_save_and_remove_files_and_registry_survive() {
    let Ok(_) = std::env::var("CONVERTER_ARTIFACT_DIR") else {
        return;
    };
    let _guard = zigbee_apiarist::controller::model::test_support::serial();
    let work = temp("save");
    database(&work);
    let dir = work.join("external_converters");
    std::fs::create_dir_all(&dir).unwrap();
    let dispatcher = dispatcher(&work, Vec::new()).await;
    let event_bus = Arc::new(std::sync::Mutex::new(EventBus::new()));
    let settings = Arc::new(std::sync::Mutex::new(Settings::new(json!({
        "advanced": {"enable_external_js": true}
    }))));
    let logger = Arc::new(std::sync::Mutex::new(Logger::new()));
    let zigbee = Zigbee::new(event_bus, settings, logger);
    zigbee.set_converter_dispatcher(dispatcher.clone());

    external::save(&zigbee, &work, "saved.js", &module("SAVED", "Save"))
        .await
        .unwrap();
    assert!(dir.join("saved.js").is_file());
    assert_eq!(
        dispatcher
            .prepare_external(&device("SAVED"))
            .await
            .unwrap()
            .unwrap()
            .metadata
            .vendor,
        "Save"
    );

    let error = external::save(&zigbee, &work, "bad.js", "module.exports = {")
        .await
        .unwrap_err();
    assert!(error.contains("invalid code"), "{error}");
    assert!(!dir.join("bad.js").exists());
    assert_eq!(
        dispatcher
            .prepare_external(&device("SAVED"))
            .await
            .unwrap()
            .unwrap()
            .metadata
            .vendor,
        "Save",
        "failed save preserves the working set"
    );

    external::remove(&zigbee, &work, "saved.js").await.unwrap();
    assert!(!dir.join("saved.js").exists());
    assert!(dispatcher
        .prepare_external(&device("SAVED"))
        .await
        .unwrap()
        .is_none());
    dispatcher.shutdown().await;
}
