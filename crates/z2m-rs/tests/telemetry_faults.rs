//! Fault-injection tests for the telemetry shipper.
//!
//! Unavailable collector is covered by `telemetry_outage.rs`. This binary
//! covers a slow collector (response delayed beyond the client timeout) and a
//! collector that returns HTTP 500. Each mode runs in a child process because
//! the recorder sink is a process-wide OnceLock.

use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.local_addr().unwrap().port()
}

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn start_server(mode: &str, port: u16, dir: &std::path::Path) -> Child {
    let server = crate_dir().join("../../tools/telemetry-server/fault_server.py");
    let cert = crate_dir().join("tests/fixtures/tls/server.crt");
    let key = crate_dir().join("tests/fixtures/tls/server.key");
    let log = std::fs::File::create(dir.join(format!("fault-{mode}.log"))).unwrap();
    let mut child = Command::new("python3")
        .arg(server)
        .args(["--cert"])
        .arg(cert)
        .args(["--key"])
        .arg(key)
        .args(["--mode", mode, "--port", &port.to_string()])
        .stdout(Stdio::from(log.try_clone().unwrap()))
        .stderr(Stdio::from(log))
        .spawn()
        .expect("start fault server");
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(10) {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return child;
        }
        if let Ok(Some(status)) = child.try_wait() {
            panic!("fault server exited: {status}");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    panic!("fault server did not listen on {port}");
}

fn run_child(mode: &str) {
    let dir = std::env::temp_dir().join(format!("z2m-fault-{mode}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let port = free_port();
    let mut server = start_server(mode, port, &dir);

    let started = Instant::now();
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["child_mode", "--exact", "--ignored", "--nocapture"])
        .env("Z2M_FAULT_MODE", mode)
        .env("Z2M_FAULT_DIR", &dir)
        .env(
            "Z2M_TELEMETRY_URL",
            format!("https://127.0.0.1:{port}/v1/events"),
        )
        .env("Z2M_TELEMETRY_TOKEN", "fault-test")
        .env(
            "Z2M_TELEMETRY_CA",
            crate_dir().join("tests/fixtures/tls/ca.crt"),
        )
        .output()
        .expect("run child");
    let elapsed = started.elapsed();
    let _ = server.kill();
    let _ = server.wait();

    let text = std::fs::read_to_string(dir.join("local.ndjson")).unwrap_or_default();
    assert!(
        output.status.success(),
        "child failed: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        elapsed < Duration::from_secs(5),
        "{mode} collector blocked the child for {elapsed:?}"
    );
    assert!(
        text.lines().count() >= 500,
        "{mode}: local diagnostics only got {} lines",
        text.lines().count()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn collector_slow_or_error_does_not_block() {
    run_child("slow");
    run_child("error");
}

/// Child entry point; ignored in a normal run.
#[test]
#[ignore]
fn child_mode() {
    let Ok(mode) = std::env::var("Z2M_FAULT_MODE") else {
        return;
    };
    let dir = std::env::var("Z2M_FAULT_DIR").expect("fault dir");
    std::env::set_var("Z2M_DIAGNOSTICS", format!("{dir}/local.ndjson"));
    std::env::set_var("Z2M_DIAGNOSTICS_LEVEL", "operational");
    std::env::set_var("Z2M_TELEMETRY_SPOOL", format!("{dir}/spool.ndjson"));
    std::env::set_var("Z2M_DIAGNOSTICS_SESSION", format!("fault-{mode}"));
    let started = Instant::now();
    for index in 0..500 {
        z2m_rs::util::hil_evidence::publish(
            "0xa4c13887bf43cc0f",
            "sensor",
            &serde_json::json!({"temperature": 20.0, "n": index}),
        );
    }
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "emit blocked for {:?}",
        started.elapsed()
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while std::fs::read_to_string(format!("{dir}/local.ndjson"))
        .map(|text| text.lines().count())
        .unwrap_or(0)
        < 500
    {
        if Instant::now() > deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
