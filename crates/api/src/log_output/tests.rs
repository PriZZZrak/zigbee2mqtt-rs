use std::fs;
use std::path::{Path, PathBuf};

use tracing_subscriber::layer::SubscriberExt;

use super::*;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("z2m-rs-logs-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A configuration in `dir` with these `advanced` settings (indented YAML lines).
fn config_in(dir: &Path, advanced: &str) -> Config {
    let yaml = format!("version: 4\nadvanced:\n{advanced}");
    fs::write(dir.join("configuration.yaml"), yaml).unwrap();
    Config::load(&dir.join("configuration.yaml")).unwrap()
}

fn config(name: &str, advanced: &str) -> (Config, PathBuf) {
    let dir = temp_dir(name);
    (config_in(&dir, advanced), dir)
}

/// Logs `lines` through the outputs, as the runtime installs them; the guard is dropped (the
/// file written out) before returning.
fn log_through(config: &Config, lines: impl FnOnce()) {
    let mut outputs = LogOutputs::open(config).unwrap();
    let subscriber = tracing_subscriber::registry().with(outputs.layers());
    tracing::subscriber::with_default(subscriber, || {
        let guard = outputs.started();
        lines();
        drop(guard);
    });
}

/// zigbee2mqtt `logger.init` with `log_output: [file]`: `<data>/log/<timestamp>/log.log`, the
/// console silenced, the outputs named in the first line.
#[test]
fn the_file_gets_the_log_in_the_data_directory() {
    let (config, dir) = config("file", "  log_output: [file]\n");
    log_through(&config, || {
        tracing::warn!(ns = "zhc:tz", "No converter");
    });
    let runs: Vec<_> = fs::read_dir(dir.join("log"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(runs.len(), 1, "{runs:?}");
    let log = fs::read_to_string(runs[0].join("log.log")).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(lines.len(), 2, "{log}");
    assert!(
        lines[0].contains(" INFO ")
            && lines[0].ends_with("Logging to console (silenced), file (filename: log.log)"),
        "{log}"
    );
    assert!(lines[1].contains(" WARN "), "{log}");
    assert!(lines[1].ends_with(" WARN zhc:tz: No converter"), "{log}");
    assert!(!log.contains('\u{1b}'), "no colours in the file");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_fixed_directory_and_file_name() {
    let dir = temp_dir("fixed");
    let advanced = format!(
        "  log_output: [console, file]\n  log_directory: {}\n  log_file: z2m.log\n",
        dir.join("logs").display()
    );
    let config = config_in(&dir, &advanced);
    log_through(&config, || tracing::info!(count = 3, name = "x", "hello"));
    let log = fs::read_to_string(dir.join("logs/z2m.log")).unwrap();
    assert!(
        log.contains("Logging to console, file (filename: z2m.log)"),
        "{log}"
    );
    let last = log.lines().last().unwrap();
    let namespace = "z2m::api::log_output::tests";
    assert!(
        last.ends_with(&format!(" INFO {namespace}: hello count=3 name=\"x\"")),
        "{log}"
    );
    fs::remove_dir_all(&dir).unwrap();
}

/// The lines `log` writes to the log file, without the first one (the outputs).
fn file_lines(name: &str, log: impl FnOnce()) -> Vec<String> {
    let dir = temp_dir(name);
    let advanced = format!(
        "  log_output: [file]\n  log_directory: {}\n  log_file: z2m.log\n",
        dir.join("logs").display()
    );
    log_through(&config_in(&dir, &advanced), log);
    let text = fs::read_to_string(dir.join("logs/z2m.log")).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    text.lines().skip(1).map(str::to_string).collect()
}

/// A device's name can't clear the screen or forge the terminal's title (tracing's escapes).
#[test]
fn escape_sequences_are_escaped() {
    let name = "\x1b[2J\x1b]0;title\x07\u{9b}31m žluť";
    let lines = file_lines("escape", || {
        tracing::warn!(device = %name, "Device '{name}' left");
    });
    let escaped = r"\x1b[2J\x1b]0;title\x07\u{9b}31m žluť";
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].ends_with(&format!(": Device '{escaped}' left device={escaped}")),
        "{lines:?}"
    );
}

/// A record of the `log` crate, as `tracing-log` turns it into an event, keeps its target and
/// doesn't show the fields that carry it.
#[test]
fn records_of_the_log_crate_keep_their_target() {
    let lines = file_lines("log-crate", || {
        tracing::warn!(
            target: "log",
            {
                log.target = "rumqttc::eventloop",
                log.module_path = "rumqttc::eventloop",
                log.file = "src/eventloop.rs",
                log.line = 42,
            },
            "Connection refused"
        );
    });
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].ends_with(" WARN rumqttc::eventloop: Connection refused"),
        "{lines:?}"
    );
}

#[test]
fn console_only_by_default() {
    let (config, dir) = config("default", "  log_level: info\n");
    let outputs = LogOutputs::open(&config).unwrap();
    assert_eq!(outputs.started, "Logging to console");
    assert_eq!(outputs.layers.len(), 1);
    assert!(!dir.join("log").exists(), "no log directory without a file");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn syslog_is_named_and_tls_left_out() {
    let (config, dir) = config("syslog", "  log_output: [syslog]\n");
    let outputs = LogOutputs::open(&config).unwrap();
    assert_eq!(outputs.started, "Logging to console (silenced), syslog");
    let config = config_in(
        &dir,
        "  log_output: [syslog]\n  log_syslog: {protocol: tls4}\n",
    );
    let outputs = LogOutputs::open(&config).unwrap();
    assert_eq!(outputs.started, "Logging to console (silenced)");
    assert_eq!(outputs.warnings.len(), 1);
    let config = config_in(
        &dir,
        "  log_output: [syslog]\n  log_syslog: {protocol: quic}\n",
    );
    let error = LogOutputs::open(&config).err().unwrap();
    assert_eq!(error.to_string(), "Invalid syslog protocol: quic");
    fs::remove_dir_all(&dir).unwrap();
}
