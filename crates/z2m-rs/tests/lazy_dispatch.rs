use std::path::{Path, PathBuf};
use std::sync::Arc;

use converter_artifact::{
    read_database, CacheConfig, FetchError, LazyConfig, ModuleFetcher, ModuleRecord,
};
use serde_json::json;
use zigbee_apiarist::controller::database::{Database, DeviceType};
use zigbee_apiarist::controller::model::device::{Device as ZhDevice, InterviewState};
use zigbee_apiarist::controller::model::entity::inject_database;
use zigbee_apiarist::controller::model::test_support::serial;

use z2m_rs::converter::{ConverterDispatcher, DispatcherConfig};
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
    let p = std::env::temp_dir().join(format!("z2m-lazy-dispatch-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}
fn database(path: &Path) {
    let record = json!({"type":"EndDevice","ieeeAddr":"0x0017880104e45519","nwkAddr":1234,"manufId":4417,"manufName":"_TZE200_locansqn","powerSource":"Battery","modelId":"TS0601","epList":[1],"endpoints":{"1":{"profId":260,"epId":1,"devId":81,"inClusterList":[0,4,5,61184],"outClusterList":[25,10]}}});
    std::fs::write(path.join("database.db"), format!("{}\n", record)).unwrap();
}
#[tokio::test]
async fn lazy_dispatcher_materializes_only_paired_module_and_prepares() {
    let _guard = serial();
    let Ok(artifact) = std::env::var("CONVERTER_ARTIFACT_DIR") else {
        return;
    };
    let artifact = PathBuf::from(artifact);
    let work = temp("work");
    let db = work.join("database.db");
    database(&work);
    let cache = work.join("cache");
    let runtime_root = work.join("runtime");
    let transport: Arc<dyn z2m_rs::converter::ConverterTransport> =
        Arc::new(z2m_rs::converter::OfflineMockTransport::new());
    let herdsman = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(".upstream/zigbee2mqtt/node_modules/zigbee-herdsman");
    let config = DispatcherConfig::new(&artifact, herdsman);
    let lazy = LazyConfig {
        artifact_dir: artifact.clone(),
        cache: CacheConfig::new(&cache),
        host_abi: 1,
        engine: "quickjs-oxide".to_owned(),
        engine_version: "0.5.0".to_owned(),
    };
    let dispatcher = ConverterDispatcher::start_lazy(
        config,
        transport,
        lazy,
        db.clone(),
        Arc::new(Source {
            dir: artifact.clone(),
        }),
        runtime_root.clone(),
        true,
    )
    .await
    .unwrap();
    let report = dispatcher.startup_report().unwrap();
    assert_eq!(report.resolved, 1);
    assert!(report.modules_loaded.iter().any(|module| module == "nous"));
    let active_root = dispatcher.runtime_root().expect("active runtime root");
    assert!(active_root.starts_with(&runtime_root));
    assert!(active_root.join("dist/devices/nous.js").is_file());
    assert!(!active_root.join("dist/devices/tuya-0.js").exists());
    assert!(runtime_root.join("active.json").is_file());
    // The same dispatcher prepares the cached module through quickjs.
    inject_database(Arc::new(std::sync::Mutex::new(Database::open(
        work.join("probe.db"),
    ))));
    ZhDevice::reset_cache();
    let zh = ZhDevice::create(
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
    zh.create_endpoint(1).unwrap();
    let prepared = dispatcher.pair_device(&zh).await;
    assert!(prepared.is_ok(), "{prepared:?}");
    let prepared = prepared.unwrap();
    // The TS0601 candidate list contains hundreds of definitions; the lazy
    // resolver must select SZ-T04 (nous.js #3), not the first TS0601 entry
    // (D5Z) that a model-only fallback would pick.
    assert_eq!(prepared.locator.file.as_deref(), Some("nous.js"));
    assert_eq!(prepared.locator.index, Some(3));
    assert_eq!(prepared.metadata.model, "SZ-T04");
    assert_eq!(prepared.metadata.vendor, "Nous");

    // A later job must reuse the same module/index. Before the locator was
    // propagated, this path loaded `zemismart.js` and failed with ENOENT.
    let meta = ConvertMeta {
        device: zh.clone(),
        state: json!({}),
        device_exposes_changed: Arc::new(|| {}),
    };
    let data = ConvertData {
        r#type: "commandDataReport".to_owned(),
        device: zh.clone(),
        endpoint: zh.get_endpoint(1).unwrap(),
        cluster: "manuSpecificTuya".to_owned(),
        data: json!({"dpValues": [{"dp": 1, "datatype": 2, "data": [0, 0, 0, 250]}]}),
        group_id: None,
        linkquality: 120,
        meta: json!({}),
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
        .expect("report must use the prepared definition");
    let converted = converted.expect("temperature report");
    assert_eq!(converted["temperature"].as_f64(), Some(25.0));
    dispatcher.shutdown().await;
}

#[tokio::test]
async fn external_lytko_still_prepares_when_lazy_artifact_has_no_definition() {
    let _guard = serial();
    let Ok(artifact) = std::env::var("CONVERTER_ARTIFACT_DIR") else {
        return;
    };
    let artifact = PathBuf::from(artifact);
    let external = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/bench/fixtures/external/L101Ze_z2m.js");
    if !external.is_file() {
        return;
    }
    let work = temp("lytko");
    let db = work.join("database.db");
    std::fs::write(&db, format!("{}\n", json!({"type":"Router","ieeeAddr":"0x0017880104e45541","nwkAddr":1234,"manufId":1,"manufName":"LYTKO","powerSource":"Mains","modelId":"L101Ze.v2","epList":[1,2,3],"endpoints":{"1":{"profId":260,"epId":1,"devId":81,"inClusterList":[0,6],"outClusterList":[25]}}})).to_string()).unwrap();
    let cache = work.join("cache");
    let runtime_root = work.join("runtime");
    let mut config = DispatcherConfig::new(
        &artifact,
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.upstream/zigbee2mqtt/node_modules/zigbee-herdsman"),
    );
    config.runtime.external_path = external;
    let transport: Arc<dyn z2m_rs::converter::ConverterTransport> =
        Arc::new(z2m_rs::converter::OfflineMockTransport::new());
    let lazy = LazyConfig {
        artifact_dir: artifact.clone(),
        cache: CacheConfig::new(&cache),
        host_abi: 1,
        engine: "quickjs-oxide".to_owned(),
        engine_version: "0.5.0".to_owned(),
    };
    let dispatcher = ConverterDispatcher::start_lazy(
        config,
        transport,
        lazy,
        db,
        Arc::new(Source { dir: artifact }),
        runtime_root,
        false,
    )
    .await
    .unwrap();
    inject_database(Arc::new(std::sync::Mutex::new(Database::open(
        work.join("probe.db"),
    ))));
    ZhDevice::reset_cache();
    let zh = ZhDevice::create(
        DeviceType::Router,
        "0x0017880104e45541",
        1234,
        Some(1),
        Some("LYTKO".to_owned()),
        Some("Mains".to_owned()),
        Some("L101Ze.v2".to_owned()),
        InterviewState::Successful,
        None,
    )
    .unwrap();
    zh.create_endpoint(1).unwrap();
    let prepared = dispatcher.prepare(&zh).await;
    assert!(prepared.is_ok(), "{prepared:?}");
    let prepared = prepared.unwrap();
    assert_eq!(prepared.metadata.model, "L101Ze.v2");
    assert!(
        !prepared
            .definition
            .exposes
            .resolve(&json!({}), &json!({}))
            .is_empty(),
        "external Lytko exposes must be preserved"
    );

    // The same external module exports five models; every model listed by the
    // device catalog must resolve, not only the first array entry.
    for (index, model) in [
        "L101Ze.v2-S",
        "L101Ze.v2-TT",
        "L101Ze.v2-TS",
        "L101Ze.v2-SS",
    ]
    .into_iter()
    .enumerate()
    {
        let ieee = format!("0x0017880104e455{:02x}", 0x42 + index);
        let variant = ZhDevice::create(
            DeviceType::Router,
            &ieee,
            0x1240 + index as u16,
            Some(1),
            Some("LYTKO".to_owned()),
            Some("Mains".to_owned()),
            Some(model.to_owned()),
            InterviewState::Successful,
            None,
        )
        .unwrap();
        variant.create_endpoint(1).unwrap();
        variant.create_endpoint(2).unwrap();
        let prepared = dispatcher.prepare(&variant).await;
        assert!(prepared.is_ok(), "{model}: {prepared:?}");
        let prepared = prepared.unwrap();
        assert_eq!(prepared.metadata.model, model);
        let mut endpoints = prepared.metadata.endpoint.clone();
        endpoints.sort();
        if model == "L101Ze.v2-S" {
            assert_eq!(
                endpoints,
                vec![("button".to_string(), 3), ("l1".to_string(), 1)],
                "{model} endpoint map"
            );
        } else {
            assert_eq!(
                endpoints,
                vec![("l1".to_string(), 1), ("l2".to_string(), 2)],
                "{model} endpoint map"
            );
        }
    }
    dispatcher.shutdown().await;
}

/// Every device in the saved HIL profile must resolve to its exact definition:
/// TS0601 -> SZ-T04 (nous.js #3), both Lytko variants -> their own external
/// model. This is the regression for the 2026-11-27 D5Z false match and the
/// external metadata cache collision.
#[tokio::test]
async fn hil_profile_selects_exact_definitions_for_all_devices() {
    let _guard = serial();
    let Ok(artifact) = std::env::var("CONVERTER_ARTIFACT_DIR") else {
        return;
    };
    let artifact = PathBuf::from(artifact);
    let external = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/bench/fixtures/external/L101Ze_z2m.js");
    let profile =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hil-profile/database.db");
    if !external.is_file() || !profile.is_file() {
        return;
    }
    let work = temp("hil-profile");
    let cache = work.join("cache");
    let runtime_root = work.join("runtime");
    let mut config = DispatcherConfig::new(
        &artifact,
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.upstream/zigbee2mqtt/node_modules/zigbee-herdsman"),
    );
    config.runtime.external_path = external;
    let transport: Arc<dyn z2m_rs::converter::ConverterTransport> =
        Arc::new(z2m_rs::converter::OfflineMockTransport::new());
    let dispatcher = ConverterDispatcher::start_lazy(
        config,
        transport,
        LazyConfig {
            artifact_dir: artifact.clone(),
            cache: CacheConfig::new(&cache),
            host_abi: 1,
            engine: "quickjs-oxide".to_owned(),
            engine_version: "0.5.0".to_owned(),
        },
        profile.clone(),
        Arc::new(Source { dir: artifact }),
        runtime_root,
        true,
    )
    .await
    .unwrap();

    let records = read_database(&profile).unwrap();
    assert_eq!(records.len(), 3);
    let mut expected = std::collections::BTreeMap::new();
    expected.insert("0xa4c13887bf43cc0f", "SZ-T04");
    expected.insert("0x404ccafffe5c4ce0", "L101Ze.v2");
    expected.insert("0x1020bafffef50ee8", "L101Ze.v2-TT");

    inject_database(Arc::new(std::sync::Mutex::new(Database::open(
        work.join("probe.db"),
    ))));
    ZhDevice::reset_cache();
    for (index, record) in records.iter().enumerate() {
        let device_type = match record.r#type.as_deref() {
            Some("Router") => DeviceType::Router,
            Some("EndDevice") => DeviceType::EndDevice,
            other => panic!("unexpected device type {other:?}"),
        };
        let zh = ZhDevice::create(
            device_type,
            &record.ieee_addr,
            0x2000 + index as u16,
            record.manufacturer_id.map(|id| id as u16),
            record.manufacturer_name.clone(),
            record.power_source.clone(),
            record.model_id.clone(),
            InterviewState::Successful,
            None,
        )
        .unwrap();
        for endpoint in &record.endpoints {
            if let Some(id) = endpoint.id {
                let _ = zh.create_endpoint(id);
            }
        }
        let prepared = dispatcher.prepare(&zh).await;
        assert!(prepared.is_ok(), "{}: {prepared:?}", record.ieee_addr);
        let prepared = prepared.unwrap();
        assert_eq!(
            prepared.metadata.model,
            *expected.get(record.ieee_addr.as_str()).unwrap(),
            "{} definition mismatch",
            record.ieee_addr
        );
    }
    dispatcher.shutdown().await;
}

/// The upstream `definition.endpoint` value is usually a function. Metadata
/// serialisation must call it, otherwise a device with `l1`/`l2` endpoints
/// fails every `/l1/set/...` command with "has no endpoint 'l1'".
#[tokio::test]
async fn external_endpoint_function_survives_metadata_preparation() {
    let _guard = serial();
    let Ok(artifact) = std::env::var("CONVERTER_ARTIFACT_DIR") else {
        return;
    };
    let artifact = PathBuf::from(artifact);
    let external = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/external-endpoint.js");
    assert!(external.is_file(), "missing {}", external.display());
    let work = temp("endpoint-function");
    let db = work.join("database.db");
    std::fs::write(
        &db,
        format!(
            "{}\n",
            json!({
                "type": "Router",
                "ieeeAddr": "0x0017880104e45561",
                "nwkAddr": 1234,
                "manufId": 1,
                "manufName": "Test",
                "powerSource": "Mains",
                "modelId": "EP-TEST",
                "epList": [1, 2],
                "endpoints": {
                    "1": {"profId": 260, "epId": 1, "devId": 81, "inClusterList": [0, 513], "outClusterList": [25]},
                    "2": {"profId": 260, "epId": 2, "devId": 81, "inClusterList": [0, 513], "outClusterList": [25]}
                }
            })
        ),
    )
    .unwrap();
    let mut config = DispatcherConfig::new(
        &artifact,
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.upstream/zigbee2mqtt/node_modules/zigbee-herdsman"),
    );
    config.runtime.external_path = external;
    let transport: Arc<dyn z2m_rs::converter::ConverterTransport> =
        Arc::new(z2m_rs::converter::OfflineMockTransport::new());
    let dispatcher = ConverterDispatcher::start_lazy(
        config,
        transport,
        LazyConfig {
            artifact_dir: artifact.clone(),
            cache: CacheConfig::new(&work.join("cache")),
            host_abi: 1,
            engine: "quickjs-oxide".to_owned(),
            engine_version: "0.5.0".to_owned(),
        },
        db,
        Arc::new(Source { dir: artifact }),
        work.join("runtime"),
        false,
    )
    .await
    .unwrap();
    inject_database(Arc::new(std::sync::Mutex::new(Database::open(
        work.join("probe.db"),
    ))));
    ZhDevice::reset_cache();
    let zh = ZhDevice::create(
        DeviceType::Router,
        "0x0017880104e45561",
        1234,
        Some(1),
        Some("Test".to_owned()),
        Some("Mains".to_owned()),
        Some("EP-TEST".to_owned()),
        InterviewState::Successful,
        None,
    )
    .unwrap();
    zh.create_endpoint(1).unwrap();
    zh.create_endpoint(2).unwrap();

    let prepared = dispatcher.prepare(&zh).await.expect("prepare external");
    assert_eq!(
        prepared.metadata.endpoint,
        vec![("l1".to_string(), 1), ("l2".to_string(), 2)]
    );
    assert_eq!(prepared.definition.endpoint, prepared.metadata.endpoint);
    dispatcher.shutdown().await;
}
