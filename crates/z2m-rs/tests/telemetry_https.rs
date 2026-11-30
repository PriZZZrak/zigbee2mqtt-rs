//! HTTPS telemetry integration: real Python collector, Rust recorder, token
//! auth, redaction and bounded local spool. Requires `python3` and openssl
//! (test fixture certificates are committed).

use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.local_addr().unwrap().port()
}

#[test]
fn ships_redacted_events_to_https_collector() {
    let crate_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = crate_dir.join("../..").canonicalize().unwrap();
    let server = root.join("tools/telemetry-server/server.py");
    let cert = crate_dir.join("tests/fixtures/tls/server.crt");
    let key = crate_dir.join("tests/fixtures/tls/server.key");
    if !server.is_file() || !cert.is_file() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("z2m-telemetry-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let port = free_port();
    let log_path = dir.join("collector.log");
    let log = std::fs::File::create(&log_path).expect("collector log");
    let mut child: Child = Command::new("python3")
        .arg(&server)
        .args(["--cert"])
        .arg(&cert)
        .args(["--key"])
        .arg(&key)
        .args(["--token", "test-token", "--dir"])
        .arg(&dir)
        .args(["--host", "127.0.0.1", "--port", &port.to_string()])
        .stderr(std::process::Stdio::from(log.try_clone().unwrap()))
        .stdout(std::process::Stdio::from(log))
        .spawn()
        .expect("start collector");
    let server_started = Instant::now();
    let mut connected = false;
    while server_started.elapsed() < Duration::from_secs(10) {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            connected = true;
            break;
        }
        if let Ok(Some(status)) = child.try_wait() {
            panic!(
                "collector exited with {status}: {}",
                std::fs::read_to_string(&log_path).unwrap_or_default()
            );
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if !connected {
        let status =
            std::fs::read_to_string(format!("/proc/{}/status", child.id())).unwrap_or_default();
        let cmdline =
            std::fs::read_to_string(format!("/proc/{}/cmdline", child.id())).unwrap_or_default();
        let _ = child.kill();
        panic!(
            "collector did not listen on {port}: {}\nstatus: {status}\ncmdline: {cmdline:?}",
            std::fs::read_to_string(&log_path).unwrap_or_default()
        );
    }

    std::env::set_var("Z2M_DIAGNOSTICS", dir.join("local.ndjson"));
    std::env::set_var("Z2M_DIAGNOSTICS_LEVEL", "full");
    std::env::set_var(
        "Z2M_TELEMETRY_URL",
        format!("https://127.0.0.1:{port}/v1/events"),
    );
    std::env::set_var("Z2M_TELEMETRY_TOKEN", "test-token");
    let ca = crate_dir.join("tests/fixtures/tls/ca.crt");
    std::env::set_var("Z2M_TELEMETRY_CA", &ca);
    std::env::set_var("Z2M_TELEMETRY_SPOOL", dir.join("spool.ndjson"));
    std::env::set_var("Z2M_DIAGNOSTICS_SESSION", "telemetry-test");

    z2m_rs::util::hil_evidence::publish(
        "0xa4c13887bf43cc0f",
        "Датчик температуры",
        &serde_json::json!({
            "temperature": 24.7,
            "network_key": "must-not-leak",
            "nested": {"password": "must-not-leak"}
        }),
    );
    z2m_rs::util::hil_evidence::error("0xa4c13887bf43cc0f", "fromZigbee", "test error");
    z2m_rs::util::hil_evidence::mqtt_in(
        "zigbee2mqtt/0xa4c13887bf43cc0f/set",
        r#"{"state":"ON","token":"must-not-leak"}"#,
    );
    z2m_rs::util::hil_evidence::mqtt_out(
        "zigbee2mqtt/0xa4c13887bf43cc0f",
        "{\"state\":\"ON\"}",
        1,
        false,
    );
    z2m_rs::util::hil_evidence::frame(
        "0xa4c13887bf43cc0f",
        1,
        &serde_json::json!("genOnOff"),
        "attributeReport",
        Some(7),
        None,
        100,
        &[0x18, 0x01, 0x00, 0x00, 0x01],
        &serde_json::json!({"onOff": true}),
    );
    z2m_rs::util::hil_evidence::znp_frame("tx", &[0xfe, 0x01, 0x21, 0x01, 0x00]);

    let started = Instant::now();
    let mut received = String::new();
    while started.elapsed() < Duration::from_secs(15) {
        let session = dir.join("telemetry-test");
        if let Ok(entries) = std::fs::read_dir(&session) {
            for entry in entries.flatten() {
                if let Ok(text) = std::fs::read_to_string(entry.path()) {
                    received.push_str(&text);
                }
            }
        }
        if received.contains("\"type\":\"publish\"")
            && received.contains("\"type\":\"error\"")
            && received.contains("\"type\":\"znp_frame\"")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let _ = child.kill();
    let _ = child.wait();

    let collector = std::fs::read_to_string(&log_path).unwrap_or_default();
    assert!(
        received.contains("\"type\":\"publish\""),
        "publish missing: {received}\ncollector: {collector}"
    );
    assert!(
        received.contains("\"type\":\"error\""),
        "error missing: {received}\ncollector: {collector}"
    );
    assert!(
        !received.contains("must-not-leak"),
        "secret leaked: {received}"
    );
    assert!(
        received.contains("\"network_key\":\"<redacted>\""),
        "{received}"
    );
    assert!(received.contains("\"type\":\"mqtt_in\""), "{received}");
    assert!(received.contains("\"type\":\"mqtt_out\""), "{received}");
    assert!(received.contains("\"type\":\"frame\""), "{received}");
    assert!(
        received.contains("\"rawData\":\"1801000001\""),
        "{received}"
    );
    assert!(received.contains("\"type\":\"znp_frame\""), "{received}");
    assert!(received.contains("\"raw\":\"fe01210100\""), "{received}");
    let local = std::fs::read_to_string(dir.join("local.ndjson")).unwrap();
    assert!(local.contains("\"type\":\"publish\""), "{local}");
    let _ = std::fs::remove_dir_all(dir);
}
