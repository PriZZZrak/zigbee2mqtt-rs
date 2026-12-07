//! Offline non-blocking evidence for a long OTA transfer.
//!
//! A fake OTA device streams many blocks while the same test process keeps
//! doing model/report lookups, real MQTT publishes through the in-process
//! broker, HTTP pings and a converter-like blocking job. The OTA task must not
//! hold the bridge event loop or a shared lock for the transfer duration.

#[path = "support/mqtt_broker.rs"]
mod mqtt_broker;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use mqtt_broker::Broker;
use zigbee_apiarist::adapter::events::ZclPayload;
use zigbee_apiarist::controller::database::{Database, DeviceType};
use zigbee_apiarist::controller::helpers::ota::{self, OtaDataSettings};
use zigbee_apiarist::controller::model::device::{Device, InterviewState};
use zigbee_apiarist::controller::model::entity::{ControllerAdapter, Entity};
use zigbee_apiarist::zspec::zcl::zcl_frame::Frame;
use zigbee_apiarist::zspec::zcl::zcl_header::{Direction, FrameControl, FrameType, Header};

use z2m_rs::event_bus::EventBus;
use z2m_rs::mqtt::{Mqtt, MqttPublishOptions};

const IEEE: &str = "0x00124b0000000001";
const NWK: u16 = 0x1234;

fn payload(command_id: u8, tsn: u8, data: Vec<u8>) -> ZclPayload {
    let mut full = vec![0x01u8, tsn, command_id];
    full.extend_from_slice(&data);
    ZclPayload {
        cluster_id: ota::GEN_OTA_CLUSTER_ID,
        data: full,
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
        address: Value::String(IEEE.to_string()),
        endpoint: 1,
        linkquality: 100,
        group_id: 0,
        was_broadcast: false,
        destination_endpoint: 1,
    }
}

fn response(tsn: u8) -> ZclPayload {
    ZclPayload {
        cluster_id: ota::GEN_OTA_CLUSTER_ID,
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
        address: Value::String(IEEE.to_string()),
        endpoint: 1,
        linkquality: 0,
        group_id: 0,
        was_broadcast: false,
        destination_endpoint: 1,
    }
}

struct OtaAdapter {
    blocks: Mutex<VecDeque<(u32, u8, u8)>>,
    upgrade: Mutex<Option<tokio::sync::oneshot::Sender<Result<ZclPayload, String>>>>,
    pending: Mutex<Vec<tokio::sync::oneshot::Sender<Result<ZclPayload, String>>>>,
    manufacturer_code: u16,
    image_type: u16,
    file_version: u32,
    responses: AtomicUsize,
}

impl OtaAdapter {
    fn new(image: &ota::OtaImage, blocks: usize) -> Arc<Self> {
        let mut queue = VecDeque::new();
        for index in 0..blocks {
            queue.push_back((index as u32 * 50, 50u8, 0x20 + index as u8));
        }
        Arc::new(Self {
            blocks: Mutex::new(queue),
            upgrade: Mutex::new(None),
            pending: Mutex::new(Vec::new()),
            manufacturer_code: image.header.manufacturer_code,
            image_type: image.header.image_type,
            file_version: image.header.file_version,
            responses: AtomicUsize::new(0),
        })
    }

    fn query(&self) -> ZclPayload {
        let mut data = vec![1u8];
        data.extend_from_slice(&self.manufacturer_code.to_le_bytes());
        data.extend_from_slice(&self.image_type.to_le_bytes());
        data.extend_from_slice(&self.file_version.to_le_bytes());
        data.extend_from_slice(&1u16.to_le_bytes());
        payload(ota::QUERY_NEXT_IMAGE_REQUEST_ID, 0x11, data)
    }

    fn block(&self, offset: u32, max: u8, tsn: u8) -> ZclPayload {
        let mut data = vec![0u8];
        data.extend_from_slice(&self.manufacturer_code.to_le_bytes());
        data.extend_from_slice(&self.image_type.to_le_bytes());
        data.extend_from_slice(&self.file_version.to_le_bytes());
        data.extend_from_slice(&offset.to_le_bytes());
        data.push(max);
        payload(ota::IMAGE_BLOCK_REQUEST_ID, tsn, data)
    }

    fn upgrade_payload(&self) -> ZclPayload {
        let mut data = vec![ota::STATUS_SUCCESS];
        data.extend_from_slice(&self.manufacturer_code.to_le_bytes());
        data.extend_from_slice(&self.image_type.to_le_bytes());
        data.extend_from_slice(&self.file_version.to_le_bytes());
        payload(ota::UPGRADE_END_REQUEST_ID, 0x13, data)
    }
}

impl ControllerAdapter for OtaAdapter {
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
        Box::pin(async { Ok(json!([0, {}])) })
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
        self.responses.fetch_add(1, Ordering::SeqCst);
        if frame.command.name == "imageBlockResponse" && self.blocks.lock().unwrap().is_empty() {
            if let Some(sender) = self.upgrade.lock().unwrap().take() {
                let _ = sender.send(Ok(self.upgrade_payload()));
            }
        }
        let tsn = frame.header.transaction_sequence_number;
        Box::pin(async move { Ok(Some(response(tsn))) })
    }

    fn send_zcl_frame_to_group(
        &self,
        _group_id: u16,
        _frame: &Frame,
        _source_endpoint: Option<u8>,
        _profile_id: Option<u16>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + '_>> {
        Box::pin(async { Ok(()) })
    }

    fn send_zcl_frame_to_all(
        &self,
        _endpoint: u8,
        _frame: &Frame,
        _source_endpoint: u8,
        _destination: u16,
        _profile_id: Option<u16>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + '_>> {
        Box::pin(async { Ok(()) })
    }

    fn wait_for_zcl(
        &self,
        _network_address: u16,
        _endpoint: u8,
        _cluster_id: u16,
        command_id: u8,
        _default_rsp_command_id: Option<u8>,
        _timeout: u64,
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
        let event = match command_id {
            ota::QUERY_NEXT_IMAGE_REQUEST_ID => Some(self.query()),
            ota::IMAGE_BLOCK_REQUEST_ID => self
                .blocks
                .lock()
                .unwrap()
                .pop_front()
                .map(|(offset, max, tsn)| self.block(offset, max, tsn)),
            _ => None,
        };
        let (sender, receiver) = tokio::sync::oneshot::channel();
        if let Some(event) = event {
            let _ = sender.send(Ok(event));
        } else if command_id == ota::UPGRADE_END_REQUEST_ID {
            *self.upgrade.lock().unwrap() = Some(sender);
        } else {
            self.pending.lock().unwrap().push(sender);
        }
        Box::pin(async move { Ok((1, receiver)) })
    }
}

#[tokio::test]
async fn long_fake_ota_keeps_reports_mqtt_http_and_jobs_moving() {
    let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.upstream/zigbee-herdsman/test/data/zbminir2_v1.0.8.ota");
    if !fixture.is_file() {
        return;
    }
    let image = ota::parse_ota_image(&std::fs::read(fixture).unwrap()).unwrap();
    let adapter = OtaAdapter::new(&image, 40);
    let database = std::env::temp_dir().join(format!(
        "z2m-ota-nonblocking-{}.db",
        zigbee_apiarist::utils::datetime::now_ms()
    ));
    zigbee_apiarist::controller::model::entity::Entity::inject_database(Arc::new(Mutex::new(
        Database::open(&database),
    )));
    Device::reset_cache();
    zigbee_apiarist::controller::model::group::Group::reset_cache();
    zigbee_apiarist::controller::model::entity::Entity::inject_adapter(adapter.clone());

    let device = Device::create(
        DeviceType::Router,
        IEEE,
        NWK,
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
    let (request, tsn) = device.notify_ota(&endpoint).await.unwrap();

    // Real MQTT client + in-process broker.
    let broker = Broker::start().await;
    let event_bus = Arc::new(Mutex::new(EventBus::new()));
    let mut mqtt = Mqtt::new(event_bus);
    mqtt.connect(&json!({
        "mqtt": {"server": broker.server(), "base_topic": "zigbee2mqtt"}
    }))
    .await
    .unwrap();

    // HTTP-ish TCP endpoint, separate from the OTA task.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let http_port = listener.local_addr().unwrap().port();
    let http_server = tokio::spawn(async move {
        for _ in 0..40 {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buffer = [0u8; 1024];
                let _ = stream.read(&mut buffer).await;
                let _ = stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                    .await;
            });
        }
    });

    let stop = Arc::new(AtomicBool::new(false));
    let reports = Arc::new(AtomicUsize::new(0));
    let report_task = {
        let stop = stop.clone();
        let reports = reports.clone();
        tokio::spawn(async move {
            while !stop.load(Ordering::SeqCst) {
                let _ = Device::by_ieee_addr(IEEE, false);
                let _ = zigbee_apiarist::controller::model::entity::Entity::adapter();
                reports.fetch_add(1, Ordering::SeqCst);
                tokio::task::yield_now().await;
            }
        })
    };

    let ota_task = tokio::spawn({
        let device = device.clone();
        let endpoint = endpoint.clone();
        let image = image.clone();
        async move {
            device
                .update_ota(
                    Some(image),
                    &request,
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
        }
    });

    let mut mqtt_published = 0;
    for index in 0..40 {
        if mqtt
            .publish(
                &format!("ota/nonblocking/{index}"),
                index.to_string(),
                MqttPublishOptions::default(),
            )
            .await
        {
            mqtt_published += 1;
        }
    }
    assert_eq!(mqtt_published, 40);
    for _ in 0..200 {
        if !broker.seen("zigbee2mqtt/ota/nonblocking/39").is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(!broker.seen("zigbee2mqtt/ota/nonblocking/39").is_empty());

    let mut http_ok = 0;
    for _ in 0..40 {
        if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", http_port)).await {
            let _ = stream
                .write_all(b"GET /health HTTP/1.0\r\nHost: localhost\r\n\r\n")
                .await;
            let mut response = String::new();
            if tokio::time::timeout(Duration::from_secs(2), stream.read_to_string(&mut response))
                .await
                .is_ok()
                && response.contains("200 OK")
            {
                http_ok += 1;
            }
        }
    }
    assert_eq!(http_ok, 40);
    http_server.abort();

    // Converter-like blocking work on the blocking pool.
    let jobs = tokio::task::spawn_blocking(|| {
        let mut sum = 0u64;
        for index in 0..50_000u64 {
            sum = sum.wrapping_add(index.wrapping_mul(31));
        }
        sum
    })
    .await
    .unwrap();
    assert_ne!(jobs, 0);

    let result = ota_task.await.unwrap().unwrap();
    stop.store(true, Ordering::SeqCst);
    report_task.await.unwrap();
    assert_eq!(
        result.1.as_ref().map(|to| to.file_version),
        Some(image.header.file_version)
    );
    assert!(reports.load(Ordering::SeqCst) > 10);
    assert!(adapter.responses.load(Ordering::SeqCst) >= 40);
}
