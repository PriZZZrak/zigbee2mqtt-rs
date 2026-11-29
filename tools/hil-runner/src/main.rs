use std::path::{Path, PathBuf};

use hil_runner::{
    Config, Fault, MockClock, MockEnv, Runner, SessionReport, SessionState, SystemClock, SystemEnv,
    Verdict, fault, iso8601, publication, raw,
};

fn arg(name: &str, fallback: Option<&str>) -> Option<String> {
    let mut iter = std::env::args().skip(1);
    while let Some(flag) = iter.next() {
        if flag == name {
            return iter.next();
        }
    }
    fallback.map(str::to_owned)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().map(String::as_str).unwrap_or("help");
    match mode {
        "status" => status(),
        "start" => start(),
        "stop" => stop(),
        "collect" => collect(),
        "backup" => backup(),
        "install-hook" => hook_install(),
        "check-hook" => hook_check(),
        _ => {
            let result = match mode {
                "run" => run(),
                "recover" => recover(),
                "simulate" => simulate(),
                "report" => report(),
                _ => {
                    usage();
                    std::process::exit(2);
                }
            };
            finish(result);
        }
    }
}

fn finish(result: Result<SessionReport, String>) {
    match result {
        Ok(report) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&report).unwrap_or_default()
            );
            println!("verdict: {:?}", report.verdict);
            std::process::exit(match report.verdict {
                Verdict::Pass => 0,
                Verdict::Fail => 1,
                Verdict::Inconclusive => 2,
                Verdict::Limited => 4,
            });
        }
        Err(error) => {
            eprintln!("hil-runner: {error}");
            std::process::exit(3);
        }
    }
}

fn status() {
    let path = match config_path() {
        Ok(path) => path,
        Err(error) => {
            eprintln!("hil-runner: {error}");
            std::process::exit(3);
        }
    };
    let config = match Config::load(&path) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("hil-runner: {error}");
            std::process::exit(3);
        }
    };
    match std::fs::read_to_string(config.state_path()) {
        Ok(text) => {
            println!("{text}");
            if text.contains("\"phase\": \"done\"") {
                std::process::exit(0);
            }
            std::process::exit(0);
        }
        Err(error) => {
            eprintln!(
                "no session state at {}: {error}",
                config.state_path().display()
            );
            std::process::exit(2);
        }
    }
}

fn start() {
    let path = match config_path() {
        Ok(path) => path,
        Err(error) => {
            eprintln!("hil-runner: {error}");
            std::process::exit(3);
        }
    };
    let config = match Config::load(&path) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("hil-runner: {error}");
            std::process::exit(3);
        }
    };
    let lock = config.report_dir.join("session.lock");
    if let Ok(text) = std::fs::read_to_string(&lock)
        && let Some(pid) = text
            .lines()
            .next()
            .and_then(|line| line.strip_prefix("pid="))
            .and_then(|value| value.parse::<u32>().ok())
        && std::path::Path::new(&format!("/proc/{pid}")).exists()
    {
        eprintln!("hil-runner: another session is active (pid {pid})");
        std::process::exit(3);
    }
    let _ = std::fs::create_dir_all(&config.report_dir);
    let log = config.report_dir.join("runner.log");
    let stdout = match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)
    {
        Ok(file) => file,
        Err(error) => {
            eprintln!("hil-runner: open {}: {error}", log.display());
            std::process::exit(3);
        }
    };
    let stderr = match stdout.try_clone() {
        Ok(file) => file,
        Err(error) => {
            eprintln!("hil-runner: clone log: {error}");
            std::process::exit(3);
        }
    };
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(error) => {
            eprintln!("hil-runner: current exe: {error}");
            std::process::exit(3);
        }
    };
    let child = std::process::Command::new("setsid")
        .arg(exe)
        .arg("run")
        .arg("--config")
        .arg(&path)
        .stdin(std::process::Stdio::null())
        .stdout(stdout)
        .stderr(stderr)
        .spawn();
    match child {
        Ok(child) => {
            println!(
                "{}",
                serde_json::json!({"started": true, "pid": child.id(), "log": log})
            );
            std::process::exit(0);
        }
        Err(error) => {
            eprintln!("hil-runner: start: {error}");
            std::process::exit(3);
        }
    }
}

fn stop() {
    let path = match config_path() {
        Ok(path) => path,
        Err(error) => {
            eprintln!("hil-runner: {error}");
            std::process::exit(3);
        }
    };
    let config = match Config::load(&path) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("hil-runner: {error}");
            std::process::exit(3);
        }
    };
    let _ = std::fs::write(config.report_dir.join("STOP"), b"stop\n");
    println!("stop requested; the runner will roll back to Node.js");
    std::process::exit(0);
}

fn hook_install() {
    let config = match Config::load(&config_path().unwrap_or_default()) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("hil-runner: {error}");
            std::process::exit(3);
        }
    };
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(error) => {
            eprintln!("hil-runner: current exe: {error}");
            std::process::exit(3);
        }
    };
    match hil_runner::install_hook(&hil_runner::hook::root_from_env(), &config, &exe) {
        Ok(path) => {
            println!("{}", serde_json::json!({"installed": path}));
            std::process::exit(0);
        }
        Err(error) => {
            eprintln!("hil-runner: install-hook: {error}");
            std::process::exit(3);
        }
    }
}

fn hook_check() {
    let config = match Config::load(&config_path().unwrap_or_default()) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("hil-runner: {error}");
            std::process::exit(3);
        }
    };
    match hil_runner::check_hook(&hil_runner::hook::root_from_env(), &config) {
        Ok(()) => {
            println!("{}", serde_json::json!({"hook": "ok"}));
            std::process::exit(0);
        }
        Err(error) => {
            eprintln!("hil-runner: check-hook: {error}");
            std::process::exit(3);
        }
    }
}

fn backup() {
    let path = match config_path() {
        Ok(path) => path,
        Err(error) => {
            eprintln!("hil-runner: {error}");
            std::process::exit(3);
        }
    };
    let config = match Config::load(&path) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("hil-runner: {error}");
            std::process::exit(3);
        }
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    match hil_runner::create_backup(&config, stamp) {
        Ok(dest) => {
            println!("{}", serde_json::json!({"backup": dest, "confirmed": true}));
            std::process::exit(0);
        }
        Err(error) => {
            eprintln!("hil-runner: backup: {error}");
            std::process::exit(3);
        }
    }
}

fn collect() {
    let path = match config_path() {
        Ok(path) => path,
        Err(error) => {
            eprintln!("hil-runner: {error}");
            std::process::exit(3);
        }
    };
    let config = match Config::load(&path) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("hil-runner: {error}");
            std::process::exit(3);
        }
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let dest = config.report_dir.join(format!("collect-{stamp}"));
    if let Err(error) = std::fs::create_dir_all(&dest) {
        eprintln!("hil-runner: create {}: {error}", dest.display());
        std::process::exit(3);
    }
    let mut copied = Vec::new();
    for name in [
        "events.ndjson",
        "events.ndjson.1",
        "raw-frames.ndjson",
        "raw-frames.ndjson.1",
        "report.json",
        "report.md",
        "session-state.json",
        "runner.log",
    ] {
        let source = config.report_dir.join(name);
        if source.is_file() {
            let target = dest.join(name);
            if std::fs::copy(&source, &target).is_ok() {
                copied.push(target);
            }
        }
    }
    if let Ok(output) = std::process::Command::new("logread").output() {
        let _ = std::fs::write(dest.join("logread.txt"), output.stdout);
    }
    let summary = serde_json::json!({
        "session_id": config.session_id,
        "collected_at": stamp,
        "files": copied,
        "free_kb": config.min_free_kb,
    });
    let _ = std::fs::write(
        dest.join("collect.json"),
        serde_json::to_string_pretty(&summary).unwrap_or_default(),
    );
    println!(
        "{}",
        serde_json::to_string_pretty(&summary).unwrap_or_default()
    );
    std::process::exit(0);
}

fn usage() {
    eprintln!(
        "usage:\n  hil-runner start   --config <session.json>\n  hil-runner status  --config <session.json>\n  hil-runner stop    --config <session.json>\n  hil-runner collect --config <session.json>\n  hil-runner backup  --config <session.json>\n  hil-runner install-hook --config <session.json>\n  hil-runner check-hook   --config <session.json>\n  hil-runner report  --config <session.json>\n  hil-runner recover --config <session.json>\n  hil-runner run     --config <session.json>   (requires HIL_APPROVED=1)\n  hil-runner simulate --scenario <name> [--dir <path>]"
    );
}

fn config_path() -> Result<PathBuf, String> {
    let path = arg("--config", None).ok_or_else(|| "--config is required".to_owned())?;
    Ok(PathBuf::from(path))
}

fn run() -> Result<SessionReport, String> {
    if std::env::var("HIL_APPROVED").ok().as_deref() != Some("1") {
        return Err(
            "real HIL session refused: set HIL_APPROVED=1 only after explicit approval".to_owned(),
        );
    }
    let config = Config::load(&config_path()?)?;
    let clock = SystemClock;
    let mut env = SystemEnv::new(config.clone())?;
    Ok(Runner::new(config, &clock, &mut env).run())
}

fn recover() -> Result<SessionReport, String> {
    let config = Config::load(&config_path()?)?;
    let clock = SystemClock;
    let mut env = SystemEnv::new(config.clone())?;
    hil_runner::recover(&config, &clock, &mut env)
}

fn report() -> Result<SessionReport, String> {
    let config = Config::load(&config_path()?)?;
    let text = std::fs::read_to_string(config.report_json_path())
        .map_err(|error| format!("read {}: {error}", config.report_json_path().display()))?;
    serde_json::from_str(&text).map_err(|error| format!("parse report: {error}"))
}

fn simulate() -> Result<SessionReport, String> {
    let scenario = arg("--scenario", Some("success")).unwrap();
    let dir = PathBuf::from(arg("--dir", Some("target/hil-sim")).unwrap());
    prepare_dir(&dir)?;
    let start_ms = 1_764_000_000_000u64;
    let clock = MockClock::new(start_ms);
    let config = simulation_config(&dir, &scenario);
    let mut env = MockEnv::new(clock.clone(), &config);
    let duration = config.duration_s * 1000;
    let report_at = start_ms + 65 * 60 * 1000;
    env = match scenario.as_str() {
        "success" => env.script(vec![
            raw(report_at - 120, &config.sensor_ieee, &[0x18, 0x01, 0x02]),
            publication(report_at, &config.sensor_ieee, 25.4, 33.0),
        ]),
        "ssh-drop" => {
            let mut config = config.clone();
            config.orchestrator_heartbeat = Some(dir.join("absent-heartbeat"));
            let mut env = MockEnv::new(clock.clone(), &config);
            env = env.script(vec![
                raw(report_at - 100, &config.sensor_ieee, &[0x18]),
                publication(report_at, &config.sensor_ieee, 25.4, 33.0),
            ]);
            let clock_for_runner = clock.clone();
            return finish_simulation(config, &clock_for_runner, env);
        }
        "no-report" => env.script(vec![]),
        "no-publish" => env.script(vec![raw(
            report_at,
            &config.sensor_ieee,
            &[0x18, 0x01, 0x02],
        )]),
        "crash" => env.script(vec![fault(10 * 60 * 1000, Fault::RustCrash)]),
        "disk-low" => env.script(vec![fault(
            10 * 60 * 1000,
            Fault::DiskLow(config.min_free_kb / 4),
        )]),
        "port-conflict" => env.script(vec![fault(10 * 60 * 1000, Fault::NodeAppears)]),
        "hashes-change" => env.script(vec![fault(10 * 60 * 1000, Fault::HashesChange)]),
        "reboot" => {
            write_recovery_state(&config, start_ms, start_ms + duration)?;
            env = env.with_rust_running(&config);
            let report = hil_runner::recover(&config, &clock, &mut env)?;
            return Ok(report);
        }
        other => return Err(format!("unknown scenario '{other}'")),
    };
    let report = Runner::new(config, &clock, &mut env).run();
    Ok(report)
}

fn finish_simulation(
    config: Config,
    clock: &MockClock,
    mut env: MockEnv,
) -> Result<SessionReport, String> {
    Ok(Runner::new(config, clock, &mut env).run())
}

fn prepare_dir(dir: &Path) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir.join("report"))
        .map_err(|error| format!("create sim report dir: {error}"))?;
    let backup = dir.join("backup");
    std::fs::create_dir_all(&backup).map_err(|error| format!("create sim backup dir: {error}"))?;
    std::fs::write(backup.join("node-data.tar.gz"), b"simulated backup")
        .map_err(|error| format!("write sim backup: {error}"))?;
    let sums = std::process::Command::new("sha256sum")
        .arg("node-data.tar.gz")
        .current_dir(&backup)
        .output()
        .map_err(|error| format!("sha256sum: {error}"))?;
    std::fs::write(backup.join("SHA256SUMS"), sums.stdout)
        .map_err(|error| format!("write sim checksums: {error}"))?;
    std::fs::write(backup.join("CONFIRMED"), b"simulated\n")
        .map_err(|error| format!("write sim confirmed: {error}"))?;
    Ok(())
}

fn simulation_config(dir: &Path, scenario: &str) -> Config {
    let config = Config {
        session_id: format!("sim-{scenario}"),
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
    };
    if scenario == "no-publish" {
        std::fs::write(
            config.raw_source.as_ref().unwrap(),
            b"{\"at\":1,\"ieee\":\"0xa4c13887bf43cc0f\",\"bytes\":\"1801\"}\n",
        )
        .unwrap();
    }
    config
}

fn write_recovery_state(config: &Config, start_ms: u64, deadline_ms: u64) -> Result<(), String> {
    let mut report = SessionReport::empty(config);
    report.started_at = iso8601(start_ms);
    report.devices = vec![hil_runner::DeviceInfo {
        ieee_address: config.sensor_ieee.clone(),
        model: "TS0601".to_owned(),
        definition: Some("SZ-T04".to_owned()),
        friendly_name: Some("Датчик температуры".to_owned()),
    }];
    let state = SessionState {
        session_id: config.session_id.clone(),
        phase: hil_runner::Phase::Running,
        started_ms: start_ms,
        deadline_ms,
        baseline_hashes: std::collections::BTreeMap::from([
            ("configuration.yaml".to_owned(), "aaa".to_owned()),
            ("database.db".to_owned(), "bbb".to_owned()),
        ]),
        report,
        config: config.clone(),
    };
    std::fs::write(
        config.state_path(),
        serde_json::to_string_pretty(&state).map_err(|error| error.to_string())?,
    )
    .map_err(|error| format!("write sim state: {error}"))
}
