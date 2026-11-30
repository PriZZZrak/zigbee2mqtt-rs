//! A dead telemetry collector must not block or stop the bridge.
//!
//! The recorder uses non-blocking `try_send` all the way to the background
//! shipper. This test points the shipper at a closed local port, emits a burst
//! and verifies that the caller returns quickly and the local file still gets
//! the events.

use std::time::{Duration, Instant};

#[test]
fn collector_outage_does_not_block_local_diagnostics() {
    let dir = std::env::temp_dir().join(format!("z2m-telemetry-outage-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("Z2M_DIAGNOSTICS", dir.join("local.ndjson"));
    std::env::set_var("Z2M_DIAGNOSTICS_LEVEL", "operational");
    std::env::set_var("Z2M_TELEMETRY_URL", "https://127.0.0.1:1/v1/events");
    std::env::set_var("Z2M_TELEMETRY_TOKEN", "unused");
    std::env::set_var("Z2M_TELEMETRY_SPOOL", dir.join("spool.ndjson"));
    std::env::set_var("Z2M_DIAGNOSTICS_SESSION", "outage-test");

    let started = Instant::now();
    for index in 0..500 {
        z2m_rs::util::hil_evidence::publish(
            "0xa4c13887bf43cc0f",
            "sensor",
            &serde_json::json!({"temperature": 20.0, "n": index}),
        );
    }
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(2),
        "diagnostics blocked the caller for {elapsed:?}"
    );

    let path = dir.join("local.ndjson");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        if text.lines().count() >= 500 {
            break;
        }
        if Instant::now() > deadline {
            panic!("local diagnostics only got {} lines", text.lines().count());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"type\":\"publish\""));
    let _ = std::fs::remove_dir_all(dir);
}
