//! MQTT converter/save/remove wiring and disabled/unsupported responses.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use converter_artifact::{CacheConfig, FetchError, LazyConfig, ModuleFetcher, ModuleRecord};
use serde_json::json;
use zigbee_apiarist::controller::database::Database;
use zigbee_apiarist::controller::model::entity::inject_database;

use z2m_rs::converter::{ConverterDispatcher, DispatcherConfig};
use z2m_rs::event_bus::EventBus;
use z2m_rs::extension::bridge::Bridge;
use z2m_rs::extension::extension::Extension;
use z2m_rs::mqtt::Mqtt;
use z2m_rs::state::State;
use z2m_rs::util::logger::Logger;
use z2m_rs::util::settings::Settings;
use z2m_rs::zigbee::Zigbee;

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
        "z2m-external-mqtt-{name}-{}-{}",
        std::process::id(),
        zigbee_apiarist::utils::datetime::now_ms()
    ));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

async fn dispatcher(work: &std::path::Path) -> Arc<ConverterDispatcher> {
    let artifact = PathBuf::from(std::env::var("CONVERTER_ARTIFACT_DIR").unwrap());
    let record = json!({"type":"EndDevice","ieeeAddr":"0x0017880104e45519","nwkAddr":1234,"manufId":4417,"manufName":"_TZE200_locansqn","powerSource":"Battery","modelId":"TS0601","epList":[1],"endpoints":{"1":{"profId":260,"epId":1,"devId":81,"inClusterList":[0,4,5,61184],"outClusterList":[25,10]}}});
    std::fs::write(work.join("database.db"), format!("{record}\n")).unwrap();
    let mut config = DispatcherConfig::new(
        &artifact,
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.upstream/zigbee2mqtt/node_modules/zigbee-herdsman"),
    );
    std::fs::create_dir_all(work.join("external_converters")).unwrap();
    config.runtime.external_roots = vec![work.join("external_converters")];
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

struct Harness {
    context: z2m_rs::extension::extension::ExtensionContext,
    mqtt: Arc<tokio::sync::Mutex<Mqtt>>,
    event_bus: Arc<Mutex<EventBus>>,
    work: PathBuf,
    dispatcher: Arc<ConverterDispatcher>,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.work);
    }
}

async fn harness(enable: bool) -> Harness {
    let work = temp(if enable { "enabled" } else { "disabled" });
    let dispatcher = dispatcher(&work).await;
    let event_bus = Arc::new(Mutex::new(EventBus::new()));
    let settings = Arc::new(Mutex::new(Settings::from_config(json!({
        "mqtt": {"server": "localhost", "base_topic": "zigbee2mqtt"},
        "advanced": {"enable_external_js": enable, "log_level": "info"}
    }))));
    let logger = Arc::new(Mutex::new(Logger::new()));
    let zigbee = Zigbee::new(event_bus.clone(), settings.clone(), logger.clone());
    zigbee.set_converter_dispatcher(dispatcher.clone());
    let state = Arc::new(Mutex::new(State::with_file(
        settings.clone(),
        event_bus.clone(),
        logger.clone(),
        work.join("state.json"),
    )));
    let mqtt = Arc::new(tokio::sync::Mutex::new(Mqtt::new(event_bus.clone())));
    let context = z2m_rs::extension::extension::ExtensionContext {
        zigbee,
        mqtt: mqtt.clone(),
        state,
        publish_entity_state: Arc::new(|_, _, _| Box::pin(async {})),
        event_bus: event_bus.clone(),
        logger,
        settings,
        enable_disable_extension: Arc::new(|_, _| Box::pin(async { Ok(()) })),
        restart: Arc::new(|| Box::pin(async {})),
        add_extension: Arc::new(|_| Box::pin(async {})),
        key: 42,
    };
    Harness {
        context,
        mqtt,
        event_bus,
        work,
        dispatcher,
    }
}

async fn send(harness: &Harness, request: &str, message: serde_json::Value) {
    harness.mqtt.lock().await.attempted.clear();
    harness.event_bus.lock().unwrap().emit_mqtt_message(json!({
        "topic": format!("zigbee2mqtt/bridge/request/{request}"),
        "message": message.to_string(),
    }));
}

async fn response(harness: &Harness, request: &str) -> serde_json::Value {
    let topic = format!("zigbee2mqtt/bridge/response/{request}");
    for _ in 0..100 {
        if let Some(payload) = harness
            .mqtt
            .lock()
            .await
            .attempted
            .iter()
            .rev()
            .find(|(published, _, _)| published == &topic)
            .map(|(_, payload, _)| payload.clone())
        {
            return serde_json::from_str(&payload).unwrap();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("no response for {request}");
}

#[tokio::test]
async fn mqtt_save_remove_and_disabled_extension_error() {
    let Ok(_) = std::env::var("CONVERTER_ARTIFACT_DIR") else {
        return;
    };
    let _guard = zigbee_apiarist::controller::model::test_support::serial();
    let previous = std::env::var_os("ZIGBEE2MQTT_DATA");
    let enabled = harness(true).await;
    std::env::set_var("ZIGBEE2MQTT_DATA", &enabled.work);
    inject_database(Arc::new(Mutex::new(Database::open(
        enabled.work.join("probe.db"),
    ))));
    let bridge = Bridge::new(enabled.context.clone());
    bridge.clone().start().await.unwrap();

    let code = r#"module.exports = [{model: "MQTT", vendor: "V", description: "d", zigbeeModel: ["MQTT"], fromZigbee: [], toZigbee: [], exposes: []}];"#;
    send(
        &enabled,
        "converter/save",
        json!({"name": "mqtt.js", "code": code}),
    )
    .await;
    let saved = response(&enabled, "converter/save").await;
    assert_eq!(saved["status"], "ok", "{saved}");
    assert!(enabled.work.join("external_converters/mqtt.js").is_file());

    send(&enabled, "converter/remove", json!({"name": "mqtt.js"})).await;
    let removed = response(&enabled, "converter/remove").await;
    assert_eq!(removed["status"], "ok", "{removed}");
    assert!(!enabled.work.join("external_converters/mqtt.js").exists());

    send(
        &enabled,
        "extension/save",
        json!({"name": "x.js", "code": "module.exports = class {};"}),
    )
    .await;
    let unsupported = response(&enabled, "extension/save").await;
    assert_eq!(unsupported["status"], "error");
    assert!(unsupported["error"]
        .as_str()
        .unwrap()
        .contains("External extensions are not supported"));

    let disabled = harness(false).await;
    std::env::set_var("ZIGBEE2MQTT_DATA", &disabled.work);
    let bridge = Bridge::new(disabled.context.clone());
    bridge.clone().start().await.unwrap();
    send(
        &disabled,
        "converter/save",
        json!({"name": "x.js", "code": "module.exports = {};"}),
    )
    .await;
    let error = response(&disabled, "converter/save").await;
    assert_eq!(error["status"], "error");
    assert!(error["error"].as_str().unwrap().contains("disabled"));

    enabled.dispatcher.shutdown().await;
    disabled.dispatcher.shutdown().await;
    if let Some(previous) = previous {
        std::env::set_var("ZIGBEE2MQTT_DATA", previous);
    } else {
        std::env::remove_var("ZIGBEE2MQTT_DATA");
    }
}
