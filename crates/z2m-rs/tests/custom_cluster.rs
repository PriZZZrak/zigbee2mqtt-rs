use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use zigbee_apiarist::controller::database::{Database, DeviceType};
use zigbee_apiarist::controller::model::device::{Device as ZhDevice, InterviewState};
use zigbee_apiarist::controller::model::entity::inject_database;
use zigbee_apiarist::zspec::zcl::utils::Cluster;

use z2m_rs::converter::transport::EndpointTransport;
use z2m_rs::converter::{ConverterDispatcher, ConverterTransport, DispatcherConfig};
use zigbee_converters::{ConvertData, ConvertMeta, OnEventBaseData, OnEventEvent, PublishCallback};

#[tokio::test]
async fn tuya_action_custom_cluster_is_applied_and_decoded() {
    let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.upstream/zigbee2mqtt/node_modules/zigbee-herdsman-converters");
    let herdsman = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.upstream/zigbee2mqtt/node_modules/zigbee-herdsman");
    if !package.is_dir() {
        return;
    }
    let db = std::env::temp_dir().join(format!("z2m-custom-cluster-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    inject_database(Arc::new(Mutex::new(Database::open(&db))));
    ZhDevice::reset_cache();
    let zh = ZhDevice::create(
        DeviceType::EndDevice,
        "0x60a423fffe6eca31",
        16587,
        Some(4098),
        Some("_TZ3000_axpdxqgu".to_owned()),
        Some("Battery".to_owned()),
        Some("TS0041".to_owned()),
        InterviewState::Successful,
        None,
    )
    .unwrap();
    zh.create_endpoint(1).unwrap();

    let resolver_zh = zh.clone();
    let resolver = Arc::new(move |_ieee: &str, id: u8| resolver_zh.get_endpoint(id));
    let target = zh.clone();
    let handler = Arc::new(move |_ieee: &str, name: &str, definition: &Value| {
        let cluster = Cluster::from_json(definition).ok_or_else(|| "invalid cluster".to_owned())?;
        target.add_custom_cluster(name, cluster)
    });
    let transport: Arc<dyn ConverterTransport> = Arc::new(EndpointTransport::with_custom_cluster(
        resolver,
        Some(handler),
    ));
    let mut config = DispatcherConfig::new(package, herdsman);
    config.runtime.host_timeout = Duration::from_secs(5);
    config.runtime.job_timeout = Duration::from_secs(30);
    let dispatcher = ConverterDispatcher::start(config, transport).await.unwrap();
    // Force the exact Moes ZT-B-EU1 entry (models-index also lists Tuya
    // TS0041 variants); production lazy resolution picks this fingerprint.
    let prepared = dispatcher
        .prepare_with_locator(
            &zh,
            z2m_rs::converter::DefinitionLocator {
                file: Some("moes.js".to_owned()),
                index: Some(41),
            },
        )
        .await
        .unwrap();
    // The package has several TS0041 variants; the selected definition must
    // still expose a Tuya genOnOff action cluster.
    assert_eq!(prepared.metadata.model, "ZT-B-EU1");
    assert!(
        prepared.definition.on_event.len() > 0,
        "ZT-B-EU1 must expose an onEvent handler for its custom cluster"
    );
    // Production starts OnEvent for existing devices; `deviceAddCustomCluster`
    // is a start handler. This must register the cluster before any configure
    // read can time out.
    let start = OnEventEvent::Start(OnEventBaseData {
        device: zh.clone(),
        state: serde_json::json!({}),
        options: serde_json::json!({}),
        device_exposes_changed: Arc::new(|| {}),
    });
    let _ = dispatcher
        .on_event(
            &prepared.source,
            &prepared.lookup_model,
            &prepared.locator,
            zh.clone(),
            start,
        )
        .await;
    let clusters = zh.custom_clusters();
    let gen_on_off = clusters
        .get("genOnOff")
        .expect("genOnOff custom cluster must be registered");
    assert!(
        gen_on_off.commands.contains_key("tuyaAction"),
        "commands: {:?}",
        gen_on_off.commands.keys().collect::<Vec<_>>()
    );

    // Regression fixture from a live press: cluster-specific command 0xfd
    // with the value byte. Production does not carry a raw-command table; it
    // resolves this and every other command from the registered definition.
    let raw = [0x01, 0x43, 0xfd, 0x01];
    let header = zigbee_apiarist::zspec::zcl::zcl_header::Header::from_buffer(&raw)
        .expect("ZCL header must parse");
    let frame = zigbee_apiarist::zspec::zcl::zcl_frame::try_from_buffer(
        0x0006,
        Some(header),
        &raw,
        &zh.custom_clusters(),
    )
    .expect("tuyaAction frame must parse");
    assert_eq!(frame.command.name, "tuyaAction");
    assert_eq!(frame.payload, serde_json::json!({"value": 1, "data": []}));

    // A different command from the same definition goes through the same
    // generic lookup; only the definition supplies the command ID/parameters.
    let raw_action2 = [0x01, 0x44, 0xfc, 0x01];
    let header2 = zigbee_apiarist::zspec::zcl::zcl_header::Header::from_buffer(&raw_action2)
        .expect("ZCL header must parse");
    let frame2 = zigbee_apiarist::zspec::zcl::zcl_frame::try_from_buffer(
        0x0006,
        Some(header2),
        &raw_action2,
        &zh.custom_clusters(),
    )
    .expect("tuyaAction2 frame must parse");
    assert_eq!(frame2.command.name, "tuyaAction2");
    assert_eq!(frame2.payload["value"].as_u64(), Some(1));

    // End-to-end fromZigbee: value 1 is the upstream "double" action.
    let published: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = published.clone();
    let callback: PublishCallback = Arc::new(move |payload| {
        sink.lock().unwrap().push(payload);
        Box::pin(async {})
    });
    let meta = ConvertMeta {
        device: zh.clone(),
        state: serde_json::json!({}),
        device_exposes_changed: Arc::new(|| {}),
    };
    let data = ConvertData {
        r#type: "commandTuyaAction".to_owned(),
        device: zh.clone(),
        endpoint: zh.get_endpoint(1).unwrap(),
        cluster: "genOnOff".to_owned(),
        data: frame.payload.clone(),
        group_id: None,
        linkquality: 100,
        meta: serde_json::json!({"zclTransactionSequenceNumber": 0x43}),
    };
    let (converted, _) = dispatcher
        .from_zigbee(
            &prepared.source,
            &prepared.lookup_model,
            &prepared.locator,
            data,
            callback,
            serde_json::json!({}),
            meta,
        )
        .await
        .expect("tuyaAction conversion");
    let converted = converted.expect("action payload");
    assert_eq!(converted["action"].as_str(), Some("double"));

    dispatcher.shutdown().await;
}
