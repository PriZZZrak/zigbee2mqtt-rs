//! Offline diagnostics overhead benchmark.
//!
//! Generates mock ZCL/MQTT/converter events through the real recorder. It never
//! opens a serial port, MQTT broker, Home Assistant or log server connection
//! unless `Z2M_TELEMETRY_URL` is set by the operator.
//!
//! ```text
//! diagnostics_bench --iterations 20000 --devices 3
//! ```

use std::time::{Duration, Instant};

use serde_json::json;
use z2m_rs::util::hil_evidence;

fn arg(name: &str, fallback: u64) -> u64 {
    let mut iter = std::env::args().skip(1);
    while let Some(flag) = iter.next() {
        if flag == name {
            return iter
                .next()
                .and_then(|value| value.parse().ok())
                .unwrap_or(fallback);
        }
    }
    fallback
}

fn memory() -> (u64, u64, u64) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let field = |name: &str| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|value| value.split_whitespace().next())
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0)
    };
    (field("VmRSS:"), field("VmSize:"), field("VmHWM:"))
}

fn file_bytes(path: &str) -> u64 {
    std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

fn cpu_ms() -> (f64, f64) {
    // /proc/self/stat fields after the command name: state is index 0,
    // utime/stime are indexes 11/12. Linux/OpenWrt uses 100 ticks/s.
    let text = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let Some((_, tail)) = text.rsplit_once(") ") else {
        return (0.0, 0.0);
    };
    let fields: Vec<&str> = tail.split_whitespace().collect();
    let field = |index: usize| {
        fields
            .get(index)
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    (field(11) * 10.0, field(12) * 10.0)
}

fn main() {
    let iterations = arg("--iterations", 20_000);
    let devices = arg("--devices", 3).max(1);
    let data = json!({"onOff": true, "currentLevel": 128});
    let payload = json!({"state": "ON", "brightness": 128});
    let cluster = json!("genOnOff");
    let raw = [0x18u8, 0x01, 0x00, 0x00, 0x01];
    let ieees: Vec<String> = (0..devices)
        .map(|index| format!("0x00124b000000{:04x}", 0x1000 + index))
        .collect();
    let diagnostics_path = std::env::var("Z2M_DIAGNOSTICS")
        .or_else(|_| std::env::var("Z2M_HIL_EVIDENCE"))
        .unwrap_or_default();

    let before = memory();
    let cpu_before = cpu_ms();
    let started = Instant::now();
    for index in 0..iterations {
        let ieee = &ieees[(index as usize) % ieees.len()];
        hil_evidence::frame(
            ieee,
            1,
            &cluster,
            "attributeReport",
            Some((index % 255) as u8),
            None,
            120,
            &raw,
            &data,
        );
        hil_evidence::decoded(ieee, "bench", "genOnOff", &data);
        hil_evidence::publish(ieee, "bench", &payload);
        hil_evidence::mqtt_in("zigbee2mqtt/bench/set", r#"{"state":"ON"}"#);
        hil_evidence::mqtt_out("zigbee2mqtt/bench", r#"{"state":"ON"}"#, 1, false);
        hil_evidence::host_request(ieee, &json!({"op": "read", "cluster": "genOnOff"}));
        hil_evidence::converter_call(ieee, "fromZigbee", None);
    }
    let elapsed = started.elapsed();
    let cpu_after = cpu_ms();
    std::thread::sleep(Duration::from_millis(500));
    let after = memory();
    let events = iterations.saturating_mul(7);
    let per_event_us = elapsed.as_secs_f64() * 1_000_000.0 / events.max(1) as f64;
    let bytes = if diagnostics_path.is_empty() {
        0
    } else {
        file_bytes(&diagnostics_path)
    };
    let report = json!({
        "iterations": iterations,
        "devices": devices,
        "events": events,
        "elapsedMs": elapsed.as_secs_f64() * 1000.0,
        "cpuUserMs": cpu_after.0 - cpu_before.0,
        "cpuSystemMs": cpu_after.1 - cpu_before.1,
        "cpuTotalMs": (cpu_after.0 - cpu_before.0) + (cpu_after.1 - cpu_before.1),
        "perEventUs": per_event_us,
        "eventsPerSecond": events as f64 / elapsed.as_secs_f64().max(0.001),
        "rssBeforeKb": before.0,
        "rssAfterKb": after.0,
        "rssPeakKb": after.2.max(before.2),
        "vmSizeKb": after.1,
        "fileBytes": bytes,
        "diagnosticsDropped": hil_evidence::dropped(),
        "telemetryDropped": hil_evidence::telemetry_dropped(),
        "telemetryFailures": hil_evidence::telemetry_failures(),
        "level": std::env::var("Z2M_DIAGNOSTICS_LEVEL").unwrap_or_else(|_| "operational".to_owned()),
        "telemetryConfigured": std::env::var("Z2M_TELEMETRY_URL").is_ok(),
    });
    println!("{}", serde_json::to_string(&report).unwrap());
}
