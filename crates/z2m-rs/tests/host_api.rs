// Converter host shim coverage for calls used by the pinned catalog.
//
// This is a converter-facing test: a synthetic external definition calls the
// device/endpoint surface and throws on any missing or wrong value. It runs
// through the real QuickJS dispatcher and the offline transport.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zigbee_apiarist::controller::database::{Database, DeviceType};
use zigbee_apiarist::controller::model::device::{Device as ZhDevice, InterviewState};
use zigbee_apiarist::controller::model::entity::inject_database;

use z2m_rs::converter::{ConverterDispatcher, DispatcherConfig, OfflineMockTransport};

#[tokio::test]
async fn device_and_endpoint_shims_expose_converter_host_api() {
    let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.upstream/zigbee2mqtt/node_modules/zigbee-herdsman-converters");
    let herdsman = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.upstream/zigbee2mqtt/node_modules/zigbee-herdsman");
    if !package.is_dir() {
        return;
    }

    let work = std::env::temp_dir().join(format!("z2m-host-api-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let external = work.join("host-api.js");
    std::fs::write(
        &external,
        r#"
exports.definitions = [{
  model: "HOST-API-TEST",
  vendor: "test",
  description: "host api fixture",
  zigbeeModel: ["HOST-API-TEST"],
  exposes: [],
  fromZigbee: [],
  toZigbee: [],
  configure: async function (device, coordinatorEndpoint) {
    if (device.powerSource !== "Battery") throw new Error("powerSource=" + device.powerSource);
    if (device.applicationVersion !== 66) throw new Error("applicationVersion=" + device.applicationVersion);
    if (device.stackVersion !== 2) throw new Error("stackVersion=" + device.stackVersion);
    if (device.hardwareVersion !== 1) throw new Error("hardwareVersion=" + device.hardwareVersion);
    if (device.zclVersion !== 3) throw new Error("zclVersion=" + device.zclVersion);
    if (device.interviewState !== "SUCCESSFUL") throw new Error("interviewState=" + device.interviewState);
    if (device.linkquality !== 120) throw new Error("linkquality=" + device.linkquality);
    if (device.checkinInterval !== 900) throw new Error("checkinInterval=" + device.checkinInterval);
    if (device.skipDefaultResponse !== true) throw new Error("skipDefaultResponse=" + device.skipDefaultResponse);

    var endpoint = device.getEndpoint(1);
    if (!endpoint) throw new Error("no endpoint");
    if (endpoint.profileID !== 260) throw new Error("profileID=" + endpoint.profileID);
    if (endpoint.deviceID !== 81) throw new Error("deviceID=" + endpoint.deviceID);
    if (!endpoint.supportsOutputCluster("genOta")) throw new Error("supportsOutputCluster");
    endpoint.saveClusterAttributeKeyValue("seMetering", {multiplier: 1, divisor: 1000});
    if (endpoint.getClusterAttributeValue("seMetering", "divisor") !== 1000) {
      throw new Error("getClusterAttributeValue");
    }
    endpoint.save();
    endpoint.addBinding("genOnOff", coordinatorEndpoint);
    if (!endpoint.hasBind("genOnOff", coordinatorEndpoint)) throw new Error("hasBind");
    if (endpoint.getBindIndex("genOnOff", coordinatorEndpoint) < 0) throw new Error("getBindIndex");

    await endpoint.report("genOnOff", {onOff: true});
    await endpoint.writeStructured("genOnOff", []);
    const reporting = await endpoint.readReportingConfig("seMetering", [{attribute: "multiplier"}]);
    if (typeof reporting !== "object") throw new Error("readReportingConfig");
    await endpoint.zclCommand("genOnOff", "on", {}, undefined, undefined, false, 1);
    await endpoint.zclCommandBroadcast(1, 0xfffd, "genOnOff", "on", {});
  },
}];
"#,
    )
    .unwrap();

    let db = work.join("probe.db");
    inject_database(Arc::new(Mutex::new(Database::open(&db))));
    ZhDevice::reset_cache();

    let zh = ZhDevice::create(
        DeviceType::Router,
        "0x0017880104e45519",
        1234,
        Some(4476),
        Some("test".to_owned()),
        Some("Battery".to_owned()),
        Some("HOST-API-TEST".to_owned()),
        InterviewState::Successful,
        None,
    )
    .unwrap();
    zh.set_application_version(66);
    zh.set_stack_version(2);
    zh.set_hardware_version(1);
    zh.set_zcl_version(3);
    zh.set_linkquality(120);
    zh.set_checkin_interval(Some(900));
    zh.set_skip_default_response(true);
    let endpoint = zh.create_endpoint(1).unwrap();
    *endpoint.profile_id.lock().unwrap() = Some(260);
    *endpoint.device_id.lock().unwrap() = Some(81);
    *endpoint.input_clusters.lock().unwrap() = vec![0, 6];
    *endpoint.output_clusters.lock().unwrap() = vec![25];

    let mut config = DispatcherConfig::new(package, herdsman);
    config.runtime.external_path = external;
    config.runtime.host_timeout = Duration::from_secs(5);
    config.runtime.job_timeout = Duration::from_secs(30);
    let transport: Arc<dyn z2m_rs::converter::ConverterTransport> =
        Arc::new(OfflineMockTransport::new());
    let dispatcher = ConverterDispatcher::start(config, transport).await.unwrap();
    let prepared = dispatcher.prepare(&zh).await.unwrap();
    assert_eq!(prepared.metadata.model, "HOST-API-TEST");
    dispatcher
        .configure(
            &prepared.source,
            &prepared.lookup_model,
            &prepared.locator,
            zh.clone(),
        )
        .await
        .unwrap_or_else(|error| panic!("configure failed: {error}"));
    dispatcher.shutdown().await;

    let _ = std::fs::remove_dir_all(&work);
}
