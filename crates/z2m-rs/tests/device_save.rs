//! `device.save()` persistence and the cross-job device spec.
//!
//! The converter mutates allow-listed device fields, calls `device.save()` and
//! the next prepared job must see the values. Network identity fields are
//! rejected by the Rust host.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use zigbee_apiarist::controller::database::{Database, DeviceType};
use zigbee_apiarist::controller::model::device::{Device as ZhDevice, InterviewState};
use zigbee_apiarist::controller::model::entity::inject_database;
use zigbee_apiarist::controller::model::test_support::serial;

use converter_runtime::HostRequest;
use z2m_rs::converter::transport::EndpointTransport;
use z2m_rs::converter::{ConverterDispatcher, ConverterTransport, DispatcherConfig, device_spec};

const IEEE: &str = "0x0017880104e45541";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[tokio::test]
async fn save_persists_allowlisted_fields_and_endpoint_clusters() {
    let _guard = serial();
    let package = root().join(".upstream/zigbee2mqtt/node_modules/zigbee-herdsman-converters");
    let herdsman = root().join(".upstream/zigbee2mqtt/node_modules/zigbee-herdsman");
    if !package.is_dir() || !herdsman.is_dir() {
        return;
    }
    let work = std::env::temp_dir().join(format!("z2m-device-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    inject_database(Arc::new(Mutex::new(Database::open(work.join("db")))));
    ZhDevice::reset_cache();

    let zh = ZhDevice::create(
        DeviceType::Router,
        IEEE,
        0x2200,
        Some(4476),
        Some("test".to_owned()),
        Some("Battery".to_owned()),
        Some("SAVE-TEST".to_owned()),
        InterviewState::Successful,
        None,
    )
    .unwrap();
    let endpoint = zh.create_endpoint(1).unwrap();
    *endpoint.input_clusters.lock().unwrap() = vec![0, 6];
    *endpoint.output_clusters.lock().unwrap() = vec![];

    let external = work.join("save.js");
    std::fs::write(
        &external,
        r#"
exports.definitions = [{
  model: "SAVE-TEST", vendor: "test", description: "save",
  zigbeeModel: ["SAVE-TEST"], exposes: [], fromZigbee: [], toZigbee: [],
  configure: async function (device) {
    device.powerSource = "Mains (single phase)";
    device.softwareBuildID = "1.2.3";
    device.meta = device.meta || {};
    device.meta.saved = 7;
    device.getEndpoint(1).outputClusters.push(6);
    await device.save();
  },
}];
"#,
    )
    .unwrap();

    let resolver = {
        let zh = Arc::clone(&zh);
        Arc::new(move |address: &str, id: u8| {
            (address == IEEE).then(|| zh.get_endpoint(id)).flatten()
        })
    };
    let save = {
        let zh = Arc::clone(&zh);
        Arc::new(move |address: &str, operation: &serde_json::Value| {
            if address != IEEE {
                return Err(format!("unexpected device {address}"));
            }
            z2m_rs::model::device::apply_saved_state(&zh, operation)
        })
    };
    let transport = Arc::new(EndpointTransport::new(resolver).with_device_save(save));
    let transport_trait: Arc<dyn ConverterTransport> = transport.clone();

    let mut config = DispatcherConfig::new(&package, &herdsman);
    config.runtime.external_path = external;
    config.runtime.job_timeout = Duration::from_secs(30);
    config.runtime.host_timeout = Duration::from_secs(5);
    let dispatcher = ConverterDispatcher::start(config, transport_trait)
        .await
        .unwrap();
    let prepared = dispatcher.prepare(&zh).await.unwrap();
    dispatcher
        .configure(
            &prepared.source,
            &prepared.lookup_model,
            &prepared.locator,
            zh.clone(),
        )
        .await
        .unwrap();

    assert_eq!(zh.power_source().as_deref(), Some("Mains (single phase)"));
    assert_eq!(zh.software_build_id().as_deref(), Some("1.2.3"));
    assert_eq!(zh.meta.lock().unwrap()["saved"], json!(7));
    assert_eq!(
        zh.get_endpoint(1)
            .unwrap()
            .output_clusters
            .lock()
            .unwrap()
            .as_slice(),
        &[6]
    );
    // Cross-job: the next device spec carries the persisted values.
    let spec = device_spec(&zh);
    assert_eq!(spec["powerSource"], json!("Mains (single phase)"));
    assert_eq!(spec["softwareBuildID"], json!("1.2.3"));
    assert_eq!(spec["endpoints"][0]["outputClusters"], json!([6]), "{spec}");

    // Network identity must never be accepted through device.save().
    let request = HostRequest {
        correlation_id: 1,
        job_id: 1,
        device: IEEE.to_owned(),
        operation: json!({"op":"save","fields":{"networkAddress": 1234}}),
    };
    let error = match transport.execute(&request).await {
        converter_runtime::HostResult::Err(error) => error,
        converter_runtime::HostResult::Ok(value) => panic!("identity change accepted: {value}"),
    };
    assert!(error.contains("not allowed"), "{error}");

    dispatcher.shutdown().await;
    let _ = std::fs::remove_dir_all(&work);
}
