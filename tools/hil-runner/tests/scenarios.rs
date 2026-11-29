use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use hil_runner::{
    Config, Fault, MockClock, MockEnv, Phase, Runner, SessionReport, SessionState, Verdict, fault,
    iso8601, publication, recover,
};

const START_MS: u64 = 1_764_000_000_000;
const MINUTE_MS: u64 = 60_000;

fn work_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("hil-runner-tests")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("report")).unwrap();
    std::fs::create_dir_all(dir.join("backup")).unwrap();
    std::fs::write(dir.join("backup").join("node-data.tar.gz"), b"backup").unwrap();
    let sums = std::process::Command::new("sha256sum")
        .arg("node-data.tar.gz")
        .current_dir(dir.join("backup"))
        .output()
        .unwrap();
    std::fs::write(dir.join("backup").join("SHA256SUMS"), sums.stdout).unwrap();
    std::fs::write(dir.join("backup").join("CONFIRMED"), b"confirmed\n").unwrap();
    std::fs::create_dir_all(dir.join("backups")).unwrap();
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(dir.join("data").join("configuration.yaml"), b"serial: test").unwrap();
    dir
}

fn config(dir: &Path, session: &str) -> Config {
    Config {
        session_id: session.to_owned(),
        duration_s: 90 * 60,
        poll_s: 1,
        health_s: 60,
        publish_timeout_s: 15,
        finish_on_confirmed: true,
        max_log_bytes: 256 * 1024,
        max_raw_bytes: 256 * 1024,
        max_rss_kb: 96 * 1024,
        report_after_s: 65 * 60,
        service_timeout_s: 90,
        min_free_kb: 1536,
        mqtt_host: "localhost".to_owned(),
        base_topic: "zigbee2mqtt".to_owned(),
        serial_port: "/dev/ttyUSB0".to_owned(),
        data_dir: dir.join("data"),
        node_data_dir: dir.join("data"),
        free_path: dir.join("data"),
        backup_dir: dir.join("backup"),
        backup_checksums: None,
        require_backup_checksums: true,
        require_backup_confirmed: true,
        backup_root: Some(dir.join("backups")),
        report_dir: dir.join("report"),
        node_service: "/etc/init.d/zigbee2mqtt".to_owned(),
        rust_service: "/etc/init.d/zigbee2mqtt-rs-hil".to_owned(),
        node_process: "/opt/zigbee2mqtt/index.js".to_owned(),
        rust_process: "/usr/bin/zigbee2mqtt-rs".to_owned(),
        sensor_ieee: "0xa4c13887bf43cc0f".to_owned(),
        expected_pan_id: Some(0x1a62),
        expected_channel: Some(11),
        raw_source: Some(dir.join("raw.ndjson")),
        orchestrator_heartbeat: None,
        simulate_services: true,
    }
}

fn run_with(config: Config, env: MockEnv) -> SessionReport {
    let clock = env.clock.clone();
    let mut env = env;
    Runner::new(config, clock.as_ref(), &mut env).run()
}

#[test]
fn report_after_65_virtual_minutes_passes() {
    let dir = work_dir("success");
    let config = config(&dir, "success");
    let clock = MockClock::new(START_MS);
    let at = START_MS + 65 * MINUTE_MS;
    let env = MockEnv::new(clock, &config).script(vec![
        hil_runner::sensor_measurement(at - 120, &config.sensor_ieee, &[0x18, 0x01]),
        hil_runner::bridge_publish(at - 50, &config.sensor_ieee, 25.4, 33.0),
        publication(at, &config.sensor_ieee, 25.4, 33.0),
    ]);
    let report = run_with(config.clone(), env);

    assert_eq!(report.verdict, Verdict::Pass, "{report:#?}");
    assert_eq!(report.raw_rx_total, 1);
    assert_eq!(report.raw_rx_sensor, 1);
    assert_eq!(report.decoded_events, 1);
    assert_eq!(report.mqtt_publications_sensor, 1);
    assert_eq!(report.mqtt_publications_total, 1);
    assert_eq!(report.losses, Some(0));
    assert_eq!(report.first_temperature_at, Some(iso8601(at)));
    assert_eq!(report.first_humidity_at, Some(iso8601(at)));
    let latency = report.latency_ms.expect("latency from raw frame");
    assert_eq!(latency.samples, 1);
    assert_eq!(latency.median_ms, 120);
    assert!(report.rollback.ok, "{:#?}", report.rollback);
    assert_eq!(
        report.rollback.port_owner.as_deref(),
        Some("100 /opt/zigbee2mqtt/index.js")
    );
    assert!(config.report_json_path().is_file());
    assert!(config.report_md_path().is_file());
    assert!(
        report.duration_s < 90 * 60,
        "success must finish after confirmation, got {} s",
        report.duration_s
    );
    assert!(
        report
            .notes
            .iter()
            .any(|note| note.contains("finishing early"))
    );
    let events = std::fs::read_to_string(config.report_dir.join("events.ndjson")).unwrap();
    assert!(events.contains("\"type\":\"frame\""), "{events}");
    assert!(events.contains("\"type\":\"publication\""), "{events}");
    assert!(events.contains("\"type\":\"health\""), "{events}");
    let state = std::fs::read_to_string(config.state_path()).unwrap();
    assert!(state.contains("\"phase\": \"done\""), "{state}");
}

#[test]
fn no_report_before_deadline_is_inconclusive() {
    let dir = work_dir("no-report");
    let config = config(&dir, "no-report");
    let env = MockEnv::new(MockClock::new(START_MS), &config).script(vec![]);
    let report = run_with(config, env);

    assert_eq!(report.verdict, Verdict::Inconclusive, "{report:#?}");
    assert_eq!(report.raw_rx_total, 0);
    assert_eq!(report.losses, Some(0));
    assert!(report.rollback.ok);
    assert!(
        report
            .notes
            .iter()
            .any(|note| note.contains("sleepy sensor was not polled")),
        "{report:#?}"
    );
    assert!(report.first_temperature_at.is_none());
}

#[test]
fn received_report_without_mqtt_publication_fails() {
    let dir = work_dir("no-publish");
    let config = config(&dir, "no-publish");
    let at = START_MS + 65 * MINUTE_MS;
    let env = MockEnv::new(MockClock::new(START_MS), &config).script(vec![
        hil_runner::sensor_measurement(at, &config.sensor_ieee, &[0x18, 0x01]),
    ]);
    let report = run_with(config, env);

    assert_eq!(report.verdict, Verdict::Fail, "{report:#?}");
    assert!(
        report
            .errors
            .iter()
            .any(|error| error.contains("stage: fromZigbee")),
        "{report:#?}"
    );
    assert_eq!(report.raw_rx_sensor, 1);
    assert_eq!(report.decoded_events, 0);
    assert_eq!(report.mqtt_publications_sensor, 0);
    assert_eq!(report.losses, Some(1));
    assert!(report.rollback.ok);
}

#[test]
fn rust_crash_aborts_and_rolls_back() {
    let dir = work_dir("crash");
    let config = config(&dir, "crash");
    let env = MockEnv::new(MockClock::new(START_MS), &config)
        .script(vec![fault(10 * MINUTE_MS, Fault::RustCrash)]);
    let report = run_with(config, env);

    assert_eq!(report.verdict, Verdict::Fail, "{report:#?}");
    assert!(
        report
            .errors
            .iter()
            .any(|error| error.contains("Rust process is no longer"))
    );
    assert!(report.rollback.ok, "{:#?}", report.rollback);
}

#[test]
fn ssh_disconnect_does_not_gate_the_deadline() {
    let dir = work_dir("ssh-drop");
    let mut config = config(&dir, "ssh-drop");
    config.orchestrator_heartbeat = Some(dir.join("absent-heartbeat"));
    let at = START_MS + 65 * MINUTE_MS;
    let env = MockEnv::new(MockClock::new(START_MS), &config).script(vec![
        hil_runner::sensor_measurement(at - 80, &config.sensor_ieee, &[0x18]),
        hil_runner::bridge_publish(at - 40, &config.sensor_ieee, 24.0, 40.0),
        publication(at, &config.sensor_ieee, 24.0, 40.0),
    ]);
    let report = run_with(config.clone(), env);

    assert_eq!(report.verdict, Verdict::Pass, "{report:#?}");
    assert!(
        report
            .notes
            .iter()
            .any(|note| note.contains("heartbeat is stale")),
        "{report:#?}"
    );
    let events = std::fs::read_to_string(config.report_dir.join("events.ndjson")).unwrap();
    assert!(events.contains("\"type\":\"publication\""), "{events}");
}

#[test]
fn reboot_recovery_restores_node_and_marks_fail() {
    let dir = work_dir("reboot");
    let config = config(&dir, "reboot");
    let clock = MockClock::new(START_MS + 10 * MINUTE_MS);
    let mut report = SessionReport::empty(&config);
    report.started_at = iso8601(START_MS);
    report.devices = vec![hil_runner::DeviceInfo {
        ieee_address: config.sensor_ieee.clone(),
        model: "TS0601".to_owned(),
        definition: Some("SZ-T04".to_owned()),
        friendly_name: Some("Датчик температуры".to_owned()),
    }];
    let state = SessionState {
        session_id: config.session_id.clone(),
        phase: Phase::Running,
        started_ms: START_MS,
        deadline_ms: START_MS + 90 * MINUTE_MS,
        baseline_hashes: BTreeMap::from([
            ("configuration.yaml".to_owned(), "aaa".to_owned()),
            ("database.db".to_owned(), "bbb".to_owned()),
        ]),
        report,
        config: config.clone(),
    };
    std::fs::write(
        config.state_path(),
        serde_json::to_string_pretty(&state).unwrap(),
    )
    .unwrap();

    std::fs::write(
        config.report_dir.join("events.ndjson"),
        b"{\"type\":\"frame\",\"at\":1}\n",
    )
    .unwrap();
    let mut env = MockEnv::new(clock.clone(), &config).with_rust_running(&config);
    let report = recover(&config, clock.as_ref(), &mut env).unwrap();
    assert!(config.report_dir.join("events.ndjson").is_file());

    assert_eq!(report.verdict, Verdict::Fail);
    assert!(report.rollback.node_online, "{:#?}", report.rollback);
    assert!(report.rollback.coordinator_ok);
    assert!(report.rollback.config_unchanged);
    assert!(
        report
            .errors
            .iter()
            .any(|error| error.contains("recovered from phase"))
    );
    let check = std::fs::read_to_string(config.report_json_path()).unwrap();
    assert!(check.contains("\"verdict\": \"FAIL\""));
}

#[test]
fn low_disk_before_start_does_not_start_rust() {
    let dir = work_dir("disk-preflight");
    let config = config(&dir, "disk-preflight");
    let env = MockEnv::new(MockClock::new(START_MS), &config).with_free_kb(config.min_free_kb / 2);
    let clock = env.clock.clone();
    let mut env = env;
    let report = Runner::new(config, clock.as_ref(), &mut env).run();

    assert_eq!(report.verdict, Verdict::Fail);
    assert!(
        report
            .errors
            .iter()
            .any(|error| error.contains("free space"))
    );
    assert!(
        !env.services
            .iter()
            .any(|(action, service)| action == "start" && service.contains("zigbee2mqtt-rs")),
        "{:?}",
        env.services
    );
    assert!(env.node_alive);
}

#[test]
fn low_disk_during_run_rolls_back() {
    let dir = work_dir("disk-run");
    let config = config(&dir, "disk-run");
    let low = config.min_free_kb / 4;
    let env = MockEnv::new(MockClock::new(START_MS), &config)
        .script(vec![fault(10 * MINUTE_MS, Fault::DiskLow(low))]);
    let report = run_with(config, env);

    assert_eq!(report.verdict, Verdict::Fail);
    assert!(
        report
            .errors
            .iter()
            .any(|error| error.contains("free space"))
    );
    assert!(report.rollback.ok);
}

#[test]
fn node_reappearing_on_the_port_aborts() {
    let dir = work_dir("port-conflict");
    let config = config(&dir, "port-conflict");
    let env = MockEnv::new(MockClock::new(START_MS), &config)
        .script(vec![fault(10 * MINUTE_MS, Fault::NodeAppears)]);
    let report = run_with(config, env);

    assert_eq!(report.verdict, Verdict::Fail);
    assert!(
        report
            .errors
            .iter()
            .any(|error| error.contains("Node.js still holds"))
    );
    assert!(report.rollback.ok);
}

#[test]
fn hung_rust_is_killed_during_rollback() {
    let dir = work_dir("hung-rust");
    let config = config(&dir, "hung-rust");
    let low = config.min_free_kb / 4;
    let mut env = MockEnv::new(MockClock::new(START_MS), &config)
        .script(vec![fault(10 * MINUTE_MS, Fault::DiskLow(low))]);
    env.rust_hung = true;
    let report = run_with(config, env);

    assert_eq!(report.verdict, Verdict::Fail);
    assert!(report.rollback.ok, "{:#?}", report.rollback);
    assert_eq!(
        report.rollback.port_owner.as_deref(),
        Some("100 /opt/zigbee2mqtt/index.js")
    );
}

#[test]
fn changed_configuration_fails_rollback_verification() {
    let dir = work_dir("hashes");
    let config = config(&dir, "hashes");
    let env = MockEnv::new(MockClock::new(START_MS), &config)
        .script(vec![fault(10 * MINUTE_MS, Fault::HashesChange)]);
    let report = run_with(config, env);

    assert_eq!(report.verdict, Verdict::Fail);
    assert!(!report.rollback.config_unchanged);
    assert!(!report.rollback.ok);
}

#[test]
fn preflight_requires_a_non_tmp_backup() {
    let dir = work_dir("backup-missing");
    let mut config = config(&dir, "backup-missing");
    config.backup_dir = PathBuf::from("/tmp");
    let env = MockEnv::new(MockClock::new(START_MS), &config);
    let clock = env.clock.clone();
    let mut env = env;
    let report = Runner::new(config, clock.as_ref(), &mut env).run();

    assert_eq!(report.verdict, Verdict::Fail);
    assert!(
        report
            .errors
            .iter()
            .any(|error| error.contains("must not be under /tmp"))
    );
    assert!(env.node_alive);
}

#[test]
fn report_contains_every_required_field() {
    let dir = work_dir("schema");
    let config = config(&dir, "schema");
    let at = START_MS + 65 * MINUTE_MS;
    let env = MockEnv::new(MockClock::new(START_MS), &config).script(vec![
        hil_runner::sensor_measurement(at - 100, &config.sensor_ieee, &[0x18]),
        hil_runner::bridge_publish(at - 50, &config.sensor_ieee, 22.5, 51.0),
        publication(at, &config.sensor_ieee, 22.5, 51.0),
    ]);
    let report = run_with(config, env);
    let value = serde_json::to_value(&report).unwrap();
    for key in [
        "session_id",
        "started_at",
        "ended_at",
        "duration_s",
        "configured_duration_s",
        "devices",
        "raw_rx_total",
        "raw_rx_sensor",
        "decoded_events",
        "mqtt_publications_total",
        "mqtt_publications_sensor",
        "retained_ignored",
        "losses",
        "data_quality",
        "first_temperature_at",
        "first_humidity_at",
        "latency_ms",
        "raw_frames",
        "errors",
        "rollback",
        "verdict",
    ] {
        assert!(value.get(key).is_some(), "missing {key}");
    }
    assert_eq!(value["verdict"], "PASS", "{report:#?}");
}

#[test]
fn retained_publication_is_not_counted_as_fresh() {
    let dir = work_dir("retained");
    let mut config = config(&dir, "retained");
    config.raw_source = None;
    let at = START_MS + 65 * MINUTE_MS;
    let env = MockEnv::new(MockClock::new(START_MS), &config).script(vec![
        publication(START_MS - 5_000, &config.sensor_ieee, 20.0, 45.0),
        hil_runner::bridge_publish(at - 50, &config.sensor_ieee, 25.0, 50.0),
        publication(at, &config.sensor_ieee, 25.0, 50.0),
    ]);
    let report = run_with(config, env);

    assert_eq!(report.retained_ignored, 1);
    assert_eq!(report.mqtt_publications_total, 1);
    assert_eq!(report.mqtt_publications_sensor, 1);
    assert_eq!(report.first_temperature_at, Some(iso8601(at)));
    // No raw capture: the best possible result is LIMITED, never PASS.
    assert_eq!(report.verdict, Verdict::Limited);
    assert_eq!(report.losses, None);
}

#[test]
fn backup_creates_confirmed_copies_without_deleting_previous() {
    let dir = work_dir("backup-copies");
    let config = config(&dir, "backup-copies");
    std::fs::write(dir.join("data").join("configuration.yaml"), b"conf").unwrap();
    std::fs::write(dir.join("data").join("database.db"), b"db").unwrap();
    let first = hil_runner::create_backup(&config, 1).unwrap();
    let second = hil_runner::create_backup(&config, 2).unwrap();
    assert!(first.is_dir() && second.is_dir());
    assert!(first.join("SHA256SUMS").is_file());
    assert!(first.join("CONFIRMED").is_file());
    assert!(second.join("CONFIRMED").is_file());
    assert!(
        first.join("node-data.tar.gz").is_file(),
        "the previous confirmed copy must not be deleted"
    );
    let verify = std::process::Command::new("sha256sum")
        .arg("-c")
        .arg("SHA256SUMS")
        .current_dir(&first)
        .output()
        .unwrap();
    assert!(verify.status.success(), "{verify:?}");
}

#[test]
fn preflight_rejects_a_bad_backup_checksum() {
    let dir = work_dir("backup-bad-sum");
    let config = config(&dir, "backup-bad-sum");
    std::fs::write(
        dir.join("backup").join("SHA256SUMS"),
        b"0000000000000000000000000000000000000000000000000000000000000000  node-data.tar.gz\n",
    )
    .unwrap();
    let env = MockEnv::new(MockClock::new(START_MS), &config);
    let clock = env.clock.clone();
    let mut env = env;
    let report = Runner::new(config, clock.as_ref(), &mut env).run();

    assert_eq!(report.verdict, Verdict::Fail);
    assert!(
        report
            .errors
            .iter()
            .any(|error| error.contains("checksum mismatch")),
        "{report:#?}"
    );
    assert!(!env.services.iter().any(|(action, _)| action == "start"));
}

#[test]
fn foreign_temperature_does_not_pass_or_set_sensor_timestamps() {
    let dir = work_dir("foreign");
    let config = config(&dir, "foreign");
    let at = START_MS + 65 * MINUTE_MS;
    let env = MockEnv::new(MockClock::new(START_MS), &config).script(vec![publication(
        at,
        "0x404ccafffe5c4ce0",
        30.0,
        50.0,
    )]);
    let report = run_with(config, env);

    assert_eq!(report.mqtt_publications_total, 1);
    assert_eq!(report.mqtt_publications_sensor, 0);
    assert_eq!(report.decoded_events, 0);
    assert_eq!(report.first_temperature_at, None);
    assert_eq!(report.verdict, Verdict::Inconclusive, "{report:#?}");
}

#[test]
fn retained_temperature_alone_is_not_a_pass() {
    let dir = work_dir("retained-only");
    let config = config(&dir, "retained-only");
    let at = START_MS + 65 * MINUTE_MS;
    let env = MockEnv::new(MockClock::new(START_MS), &config).script(vec![
        hil_runner::retained_publication(at, &config.sensor_ieee, 25.0, 50.0),
    ]);
    let report = run_with(config, env);

    assert_eq!(report.retained_ignored, 1);
    assert_eq!(report.mqtt_publications_sensor, 0);
    assert_eq!(report.first_temperature_at, None);
    assert_eq!(report.verdict, Verdict::Inconclusive, "{report:#?}");
}

#[test]
fn mqtt_without_raw_is_limited_and_losses_are_unknown() {
    let dir = work_dir("mqtt-only");
    let mut config = config(&dir, "mqtt-only");
    config.raw_source = None;
    let at = START_MS + 65 * MINUTE_MS;
    let env = MockEnv::new(MockClock::new(START_MS), &config).script(vec![
        hil_runner::bridge_publish(at - 50, &config.sensor_ieee, 25.0, 50.0),
        publication(at, &config.sensor_ieee, 25.0, 50.0),
    ]);
    let report = run_with(config, env);

    assert_eq!(report.verdict, Verdict::Limited, "{report:#?}");
    assert_eq!(report.losses, None);
    assert_eq!(report.raw_rx_sensor, 0);
    assert_eq!(report.mqtt_publications_sensor, 1);
    assert_eq!(
        report.data_quality,
        hil_runner::model::DataQuality::MqttOnly
    );
}

#[test]
fn report_after_window_notes_without_premature_fail() {
    let dir = work_dir("report-after");
    let config = config(&dir, "report-after");
    let env = MockEnv::new(MockClock::new(START_MS), &config).script(vec![]);
    let report = run_with(config, env);

    assert_eq!(report.verdict, Verdict::Inconclusive);
    assert!(
        report
            .notes
            .iter()
            .any(|note| note.contains("sleep window is still open")),
        "{report:#?}"
    );
    assert!(
        !report.errors.iter().any(|error| error.contains("publish")),
        "{report:#?}"
    );
}

#[test]
fn event_log_rotation_bounds_evidence_size() {
    let dir = work_dir("log-fill");
    let mut config = config(&dir, "log-fill");
    config.max_log_bytes = 512;
    let at = START_MS + 65 * MINUTE_MS;
    let mut script = Vec::new();
    for index in 0..200 {
        script.push(hil_runner::sensor_measurement(
            at - 200 + index,
            &config.sensor_ieee,
            &[0x18, index as u8],
        ));
    }
    script.push(hil_runner::bridge_publish(
        at - 50,
        &config.sensor_ieee,
        25.0,
        50.0,
    ));
    script.push(publication(at, &config.sensor_ieee, 25.0, 50.0));
    let env = MockEnv::new(MockClock::new(START_MS), &config).script(script);
    let report = run_with(config.clone(), env);

    let events = std::fs::metadata(config.report_dir.join("events.ndjson"))
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    assert!(events <= 512, "events.ndjson grew to {events} bytes");
    assert!(config.report_dir.join("events.ndjson.1").is_file());
    assert_eq!(report.raw_rx_sensor, 200);
    assert_eq!(report.losses, Some(199));
    assert_eq!(report.verdict, Verdict::Fail, "{report:#?}");
}

#[test]
fn boot_hook_installs_and_is_verified_offline() {
    let dir = work_dir("hook");
    let config = config(&dir, "hook");
    std::fs::write(config.state_path(), b"{}").unwrap();
    let root = dir.join("root");
    std::fs::create_dir_all(&root).unwrap();
    let init =
        hil_runner::install_hook(&root, &config, std::path::Path::new("/usr/bin/hil-runner"))
            .unwrap();
    assert!(init.is_file());
    hil_runner::check_hook(&root, &config).unwrap();

    let text = std::fs::read_to_string(&init).unwrap();
    assert!(text.contains("recover --config"), "{text}");
    std::fs::remove_file(hil_runner::hook::rc_path(&root)).unwrap();
    assert!(hil_runner::check_hook(&root, &config).is_err());
    // No service or hardware action was performed by install/check.
}

#[test]
fn collect_copies_evidence_without_deleting_originals() {
    let dir = work_dir("collect");
    let config = config(&dir, "collect");
    std::fs::write(config.report_dir.join("events.ndjson"), b"events\n").unwrap();
    std::fs::write(config.report_dir.join("raw-frames.ndjson"), b"raw\n").unwrap();
    std::fs::write(config.report_dir.join("report.json"), b"{}\n").unwrap();
    let dest = hil_runner::collect_evidence(&config, 1).unwrap();
    assert!(dest.join("events.ndjson").is_file());
    assert!(dest.join("raw-frames.ndjson").is_file());
    assert!(dest.join("collect.json").is_file());
    assert!(config.report_dir.join("events.ndjson").is_file());
    assert!(config.report_dir.join("raw-frames.ndjson").is_file());
}

#[test]
fn boot_recovery_of_a_done_session_is_a_noop() {
    let dir = work_dir("hook-done");
    let config = config(&dir, "hook-done");
    let report = SessionReport::empty(&config);
    let state = SessionState {
        session_id: config.session_id.clone(),
        phase: Phase::Done,
        started_ms: START_MS,
        deadline_ms: START_MS + 1000,
        baseline_hashes: BTreeMap::new(),
        report,
        config: config.clone(),
    };
    std::fs::write(
        config.state_path(),
        serde_json::to_string_pretty(&state).unwrap(),
    )
    .unwrap();
    let clock = MockClock::new(START_MS);
    let mut env = MockEnv::new(clock.clone(), &config);
    let report = recover(&config, clock.as_ref(), &mut env).unwrap();
    assert_eq!(report.verdict, Verdict::Inconclusive);
    assert!(
        env.services.is_empty(),
        "a finished session must not touch services: {:?}",
        env.services
    );
}

#[test]
fn stop_flag_rolls_back_and_keeps_evidence_files() {
    let dir = work_dir("stop-flag");
    let config = config(&dir, "stop-flag");
    std::fs::write(config.report_dir.join("STOP"), b"stop\n").unwrap();
    let env = MockEnv::new(MockClock::new(START_MS), &config);
    let report = run_with(config.clone(), env);

    assert_eq!(report.verdict, Verdict::Fail);
    assert!(
        report
            .errors
            .iter()
            .any(|error| error.contains("stop requested"))
    );
    assert!(report.rollback.ok);
    assert!(config.report_dir.join("report.json").is_file());
    assert!(config.report_dir.join("session-state.json").is_file());
    assert!(!config.report_dir.join("STOP").exists());
}

#[test]
fn unknown_raw_ieee_is_not_matched_to_the_sensor_publication() {
    let dir = work_dir("unknown-ieee");
    let config = config(&dir, "unknown-ieee");
    let at = START_MS + 65 * MINUTE_MS;
    let env = MockEnv::new(MockClock::new(START_MS), &config).script(vec![
        hil_runner::raw_unknown_ieee(at - 100, &[0x18]),
        publication(at, &config.sensor_ieee, 25.0, 50.0),
    ]);
    let report = run_with(config, env);

    assert_eq!(report.raw_rx_total, 1);
    assert_eq!(report.raw_rx_sensor, 0);
    assert_eq!(report.decoded_events, 0);
    assert_eq!(report.verdict, Verdict::Inconclusive, "{report:#?}");
}

#[test]
fn rss_limit_aborts_and_rolls_back() {
    let dir = work_dir("rss-limit");
    let mut config = config(&dir, "rss-limit");
    config.max_rss_kb = 1024;
    let env = MockEnv::new(MockClock::new(START_MS), &config).with_rss(200, 4096);
    let report = run_with(config, env);

    assert_eq!(report.verdict, Verdict::Fail);
    assert!(
        report
            .errors
            .iter()
            .any(|error| error.contains("RSS limit")),
        "{report:#?}"
    );
    assert!(report.rollback.ok);
}

#[test]
fn live_cached_state_without_bridge_evidence_is_ignored() {
    let dir = work_dir("cached-live");
    let mut config = config(&dir, "cached-live");
    config.raw_source = None;
    let at = START_MS + 65 * MINUTE_MS;
    let env = MockEnv::new(MockClock::new(START_MS), &config).script(vec![publication(
        at,
        &config.sensor_ieee,
        25.0,
        50.0,
    )]);
    let report = run_with(config, env);

    assert_eq!(report.cached_publications_ignored, 1);
    assert_eq!(report.mqtt_publications_sensor, 0);
    assert_eq!(report.first_temperature_at, None);
    assert_eq!(report.verdict, Verdict::Inconclusive, "{report:#?}");
}

#[test]
fn bridge_publish_without_mqtt_fails_at_publish_stage() {
    let dir = work_dir("bridge-no-mqtt");
    let config = config(&dir, "bridge-no-mqtt");
    let at = START_MS + 65 * MINUTE_MS;
    let env = MockEnv::new(MockClock::new(START_MS), &config).script(vec![
        hil_runner::sensor_measurement(at - 100, &config.sensor_ieee, &[0x18]),
        hil_runner::bridge_publish(at - 50, &config.sensor_ieee, 25.0, 50.0),
    ]);
    let report = run_with(config, env);

    assert_eq!(report.verdict, Verdict::Fail);
    assert!(
        report
            .errors
            .iter()
            .any(|error| error.contains("stage: state -> publish")),
        "{report:#?}"
    );
}
