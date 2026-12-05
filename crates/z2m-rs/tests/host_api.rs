// Converter host shim coverage for calls used by the pinned catalog.
//
// This is a converter-facing test: a synthetic external definition calls the
// device/endpoint surface and throws on any missing or wrong value. It runs
// through the real QuickJS dispatcher and the offline transport.

use serde_json::json;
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
var iconv = require("iconv-lite");
var events = require("node:events");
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

    await device.interview(true);

    var emitter = new events();
    var seen = 0;
    emitter.on("value", function () { seen++; });
    emitter.emit("value");
    if (seen !== 1) throw new Error("EventEmitter.emit");
    var unsupported = null;
    try { iconv.default.encode("hello", "GB2312"); }
    catch (error) { unsupported = error.message; }
    if (!unsupported || unsupported.indexOf("not supported") < 0) {
      throw new Error("iconv-lite must fail explicitly when called: " + unsupported);
    }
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
    let offline = Arc::new(OfflineMockTransport::new());
    let transport: Arc<dyn z2m_rs::converter::ConverterTransport> = offline.clone();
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

    // The shim must send the persistence host operation; the real transport
    // applies it to the Rust endpoint (covered by endpoint_transport).
    assert!(
        offline.calls().iter().any(|call| {
            call["op"] == "saveClusterAttributeKeyValue"
                && call["cluster"] == "seMetering"
                && call["list"]["divisor"] == 1000
        }),
        "saveClusterAttributeKeyValue host operation was not sent: {:?}",
        offline.calls()
    );

    // The next JS job must receive persisted cluster attributes in its device
    // spec, so fromZigbee.metering can read multiplier/divisor.
    zh.get_endpoint(1)
        .unwrap()
        .save_cluster_attribute_key_value(json!("seMetering"), json!({"divisor": 1000}));
    let spec = z2m_rs::converter::device_spec(&zh);
    assert_eq!(
        spec["endpoints"][0]["clusters"]["seMetering"]["attributes"]["divisor"],
        json!(1000)
    );
    dispatcher.shutdown().await;

    let _ = std::fs::remove_dir_all(&work);
}

#[tokio::test]
async fn unknown_host_operation_is_counted_without_payload_retention() {
    use converter_runtime::HostRequest;
    use z2m_rs::converter::transport::unknown_host_ops;
    use z2m_rs::converter::ConverterTransport;

    let before = unknown_host_ops();
    let transport = OfflineMockTransport::new();
    let request = HostRequest {
        correlation_id: 1,
        job_id: 1,
        device: "0x0017880104e45519".to_owned(),
        operation: json!({"op": "not-a-host-op", "secret": "must-not-be-retained"}),
    };
    let error = match transport.execute(&request).await {
        converter_runtime::HostResult::Err(error) => error,
        converter_runtime::HostResult::Ok(value) => panic!("unknown op accepted: {value}"),
    };
    assert!(error.contains("not-a-host-op"), "{error}");
    assert_eq!(unknown_host_ops(), before + 1);
}
