use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use hil_runner::{
    Config, Fault, MockClock, MockEnv, Phase, Runner, SessionReport, SessionState, Verdict, fault,
    iso8601, publication, raw, recover,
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
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(dir.join("data").join("configuration.yaml"), b"serial: test").unwrap();
    dir
}

fn config(dir: &Path, session: &str) -> Config {
    Config {
        session_id: session.to_owned(),
        duration_s: 90 * 60,
        poll_s: 60,
        report_after_s: 65 * 60,
        service_timeout_s: 90,
        min_free_kb: 8 * 1024,
        mqtt_host: "localhost".to_owned(),
        base_topic: "zigbee2mqtt".to_owned(),
        serial_port: "/dev/ttyUSB0".to_owned(),
        data_dir: dir.join("data"),
        node_data_dir: dir.join("data"),
        free_path: dir.join("data"),
        backup_dir: dir.join("backup"),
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
        raw(at - 120, &config.sensor_ieee, &[0x18, 0x01]),
        publication(at, &config.sensor_ieee, 25.4, 33.0),
    ]);
    let report = run_with(config.clone(), env);

    assert_eq!(report.verdict, Verdict::Pass, "{report:#?}");
    assert_eq!(report.incoming_reports, 1);
    assert_eq!(report.decoded_reports, 1);
    assert_eq!(report.fresh_publications, 1);
    assert_eq!(report.losses, 0);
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
    assert_eq!(report.incoming_reports, 0);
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
    let env = MockEnv::new(MockClock::new(START_MS), &config).script(vec![raw(
        at,
        &config.sensor_ieee,
        &[0x18, 0x01],
    )]);
    let report = run_with(config, env);

    assert_eq!(report.verdict, Verdict::Fail, "{report:#?}");
    assert_eq!(report.incoming_reports, 1);
    assert_eq!(report.decoded_reports, 0);
    assert_eq!(report.fresh_publications, 0);
    assert_eq!(report.losses, 1);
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
    let env = MockEnv::new(MockClock::new(START_MS), &config).script(vec![publication(
        at,
        &config.sensor_ieee,
        24.0,
        40.0,
    )]);
    let report = run_with(config, env);

    assert_eq!(report.verdict, Verdict::Pass, "{report:#?}");
    assert!(
        report
            .notes
            .iter()
            .any(|note| note.contains("heartbeat is stale")),
        "{report:#?}"
    );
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

    let mut env = MockEnv::new(clock.clone(), &config).with_rust_running(&config);
    let report = recover(&config, clock.as_ref(), &mut env).unwrap();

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
    let env = MockEnv::new(MockClock::new(START_MS), &config).script(vec![publication(
        at,
        &config.sensor_ieee,
        22.5,
        51.0,
    )]);
    let report = run_with(config, env);
    let value = serde_json::to_value(&report).unwrap();
    for key in [
        "session_id",
        "started_at",
        "ended_at",
        "duration_s",
        "configured_duration_s",
        "devices",
        "incoming_reports",
        "decoded_reports",
        "fresh_publications",
        "losses",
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
    assert_eq!(value["verdict"], "PASS");
}
