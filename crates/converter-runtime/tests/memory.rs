//! MEM-001 regression: per-job eval bytecode must not be retained for the
//! lifetime of the runtime. Run with:
//! `cargo test -p converter-runtime --test memory -- --ignored --test-threads=1`

use std::path::PathBuf;
use std::time::Duration;

use converter_runtime::{ConverterRuntime, JobRequest, RuntimeConfig};
use serde_json::json;

fn rss_kb() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    for line in status.lines() {
        if let Some(value) = line.strip_prefix("VmRSS:") {
            return value
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        }
    }
    0
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

#[test]
#[ignore = "requires the pinned .upstream converter package; MEM-001 manual regression"]
fn per_job_eval_code_is_bounded() {
    let root = root();
    let package = root.join(".upstream/zigbee2mqtt/node_modules/zigbee-herdsman-converters");
    if !package.exists() {
        return;
    }
    let mut config = RuntimeConfig::new(
        &package,
        root.join(".upstream/zigbee2mqtt/node_modules/zigbee-herdsman"),
    );
    config.external_path = root.join("tools/bench/fixtures/external/L101Ze_z2m.js");
    config.job_timeout = Duration::from_secs(5);
    let runtime = ConverterRuntime::new(config).unwrap();
    // Production always drains JobEvents. Without a consumer the bounded
    // channel backs up into pending_events, which is test-harness memory, not
    // a runtime leak.
    let events = runtime.take_events().expect("event receiver");
    std::thread::spawn(move || while events.recv().is_ok() {});
    let scenario = json!({"id": "mem", "kind": "timer-check"});

    for index in 0..500 {
        let id = runtime
            .submit(JobRequest {
                device: format!("warm-{index}"),
                scenario: scenario.clone(),
            })
            .unwrap();
        runtime.wait(id, Duration::from_secs(5)).unwrap();
    }
    std::thread::sleep(Duration::from_millis(100));
    let before = rss_kb();
    let mut checkpoints = Vec::new();
    for index in 0..60_000u64 {
        let id = runtime
            .submit(JobRequest {
                device: "mem".to_owned(),
                scenario: scenario.clone(),
            })
            .unwrap();
        runtime.wait(id, Duration::from_secs(5)).unwrap();
        if [10_000, 20_000, 30_000, 60_000].contains(&(index + 1)) {
            std::thread::sleep(Duration::from_millis(50));
            checkpoints.push((index + 1, rss_kb()));
        }
    }
    println!("mem-001: rss_before_kb={before} samples={checkpoints:?}");
    let at_30 = checkpoints
        .iter()
        .find(|(iteration, _)| *iteration == 30_000)
        .map(|(_, rss)| *rss)
        .unwrap_or(before);
    let at_60 = checkpoints.last().map(|(_, rss)| *rss).unwrap_or(at_30);
    let warm_growth = at_60.saturating_sub(at_30);
    assert!(
        warm_growth < 16 * 1024,
        "per-job state did not plateau: +{warm_growth} KiB from 30k to 60k ({checkpoints:?})"
    );
}
