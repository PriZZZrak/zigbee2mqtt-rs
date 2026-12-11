//! Diagnostics recorder and remote telemetry shipper.
//!
//! The recorder is opt-in (`Z2M_DIAGNOSTICS` or legacy `Z2M_HIL_EVIDENCE`).
//! The bridge only does a non-blocking `try_send`; a background thread writes
//! a bounded local NDJSON file and a separate shipper batches lines to an
//! HTTPS endpoint. A failed log server never blocks or stops the bridge.
//!
//! Levels (changeable without restart through the control JSON file):
//! - operational: definitions, decoded/published state, health, errors;
//! - extended: selected-device frames/host calls, with raw payload;
//! - full: all frames/host calls, bounded by time and size.
//!
//! Secrets (network keys, passwords, tokens) are redacted before writing or
//! shipping; full `configuration.yaml` is never captured.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls::{ClientConnection, RootCertStore, StreamOwned};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    Off = 0,
    Operational = 1,
    Extended = 2,
    Full = 3,
}

#[derive(Clone, Debug)]
struct Control {
    level: Level,
    ieee: HashSet<String>,
    until_ms: Option<u64>,
}

static CONTROL: OnceLock<RwLock<Control>> = OnceLock::new();
static SINK: OnceLock<Option<Sink>> = OnceLock::new();
static SESSION: OnceLock<String> = OnceLock::new();
static SEQUENCE: AtomicU64 = AtomicU64::new(0);
static DROPPED: AtomicU64 = AtomicU64::new(0);
static REMOTE_DROPPED: AtomicU64 = AtomicU64::new(0);
static WRITTEN: AtomicU64 = AtomicU64::new(0);
static SHIPPED: AtomicU64 = AtomicU64::new(0);
static POST_FAILURES: AtomicU64 = AtomicU64::new(0);
static EXTENDED_EVENTS: AtomicU64 = AtomicU64::new(0);

struct Sink {
    sender: SyncSender<String>,
    dropped: AtomicU64,
    remote_dropped: AtomicU64,
}

#[derive(Clone)]
struct Telemetry {
    url: String,
    token: String,
    spool: PathBuf,
    max_spool: u64,
    ca: Option<PathBuf>,
}

fn control() -> &'static RwLock<Control> {
    CONTROL.get_or_init(|| {
        let level = env_level();
        let ieee = std::env::var("Z2M_DIAGNOSTICS_IEEE")
            .ok()
            .map(|value| {
                value
                    .split(',')
                    .map(|item| item.trim().to_lowercase())
                    .filter(|item| !item.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        RwLock::new(Control {
            level,
            ieee,
            until_ms: None,
        })
    })
}

fn env_level() -> Level {
    let legacy = std::env::var_os("Z2M_HIL_EVIDENCE").is_some();
    match std::env::var("Z2M_DIAGNOSTICS_LEVEL")
        .unwrap_or_else(|_| if legacy { "full" } else { "operational" }.to_owned())
        .to_lowercase()
        .as_str()
    {
        "off" | "0" => Level::Off,
        "operational" | "1" => Level::Operational,
        "extended" | "2" => Level::Extended,
        "full" | "3" => Level::Full,
        _ => Level::Operational,
    }
}

fn sink() -> Option<&'static Sink> {
    SINK.get_or_init(|| {
        let path =
            std::env::var_os("Z2M_DIAGNOSTICS").or_else(|| std::env::var_os("Z2M_HIL_EVIDENCE"))?;
        if path.is_empty() {
            return None;
        }
        let path = PathBuf::from(path);
        let max_bytes = std::env::var("Z2M_DIAGNOSTICS_MAX_BYTES")
            .or_else(|_| std::env::var("Z2M_HIL_EVIDENCE_MAX"))
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(4 * 1024 * 1024);
        let control_path = std::env::var_os("Z2M_DIAGNOSTICS_CONTROL").map(PathBuf::from);
        let rotations = std::env::var("Z2M_DIAGNOSTICS_ROTATIONS")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(3)
            .min(16);
        let retention_days = std::env::var("Z2M_DIAGNOSTICS_RETENTION_DAYS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|value| *value > 0);
        let telemetry = telemetry_config();
        let (sender, receiver) = sync_channel::<String>(4096);
        let remote = telemetry.as_ref().map(|_| {
            let (remote_tx, remote_rx) = sync_channel::<String>(2048);
            let telemetry = telemetry.clone().unwrap();
            std::thread::Builder::new()
                .name("telemetry".to_owned())
                .spawn(move || shipper(telemetry, remote_rx))
                .ok();
            remote_tx
        });
        let writer_remote = remote.clone();
        std::thread::Builder::new()
            .name("diagnostics".to_owned())
            .spawn(move || {
                writer(
                    path,
                    max_bytes,
                    rotations,
                    retention_days,
                    control_path,
                    receiver,
                    writer_remote,
                )
            })
            .ok()?;
        Some(Sink {
            sender,
            dropped: AtomicU64::new(0),
            remote_dropped: AtomicU64::new(0),
        })
    })
    .as_ref()
}

fn telemetry_config() -> Option<Telemetry> {
    let url = std::env::var("Z2M_TELEMETRY_URL").ok()?;
    if !url.starts_with("https://") {
        eprintln!("diagnostics: Z2M_TELEMETRY_URL must be https://");
        return None;
    }
    Some(Telemetry {
        url,
        token: std::env::var("Z2M_TELEMETRY_TOKEN")
            .ok()
            .filter(|value| !value.is_empty())
            .or_else(|| {
                std::env::var_os("Z2M_TELEMETRY_TOKEN_FILE")
                    .and_then(|path| std::fs::read_to_string(path).ok())
                    .map(|value| value.trim().to_owned())
                    .filter(|value| !value.is_empty())
            })
            .unwrap_or_default(),
        spool: std::env::var_os("Z2M_TELEMETRY_SPOOL")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp/zigbee2mqtt-telemetry.spool")),
        max_spool: std::env::var("Z2M_TELEMETRY_MAX_BYTES")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(512 * 1024),
        ca: std::env::var_os("Z2M_TELEMETRY_CA").map(PathBuf::from),
    })
}

fn writer(
    path: PathBuf,
    max_bytes: u64,
    rotations: usize,
    retention_days: Option<u64>,
    control_path: Option<PathBuf>,
    receiver: Receiver<String>,
    remote: Option<SyncSender<String>>,
) {
    let file = match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        Ok(file) => file,
        Err(error) => {
            eprintln!("diagnostics: cannot open {}: {error}", path.display());
            return;
        }
    };
    let mut bytes = file.metadata().map(|metadata| metadata.len()).unwrap_or(0);
    let mut writer = std::io::BufWriter::new(file);
    let mut last_control = std::time::Instant::now();
    prune_rotated(&path, retention_days);
    for line in receiver {
        if last_control.elapsed() > Duration::from_secs(5) {
            last_control = std::time::Instant::now();
            if let Some(path) = &control_path {
                reload_control(path);
            }
        }
        let line_bytes = line.len() as u64 + 1;
        if bytes.saturating_add(line_bytes) > max_bytes {
            let _ = writer.flush();
            if let Err(error) = rotate(&path, rotations) {
                eprintln!("diagnostics: rotate {}: {error}", path.display());
                return;
            }
            match std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
            {
                Ok(next) => {
                    writer = std::io::BufWriter::new(next);
                    bytes = 0;
                }
                Err(error) => {
                    eprintln!("diagnostics: reopen {}: {error}", path.display());
                    return;
                }
            }
            prune_rotated(&path, retention_days);
        }
        if writeln!(writer, "{line}").is_err() {
            return;
        }
        let _ = writer.flush();
        bytes = bytes.saturating_add(line_bytes);
        WRITTEN.fetch_add(1, Ordering::Relaxed);
        if let Some(remote) = &remote {
            match remote.try_send(line) {
                Ok(()) => {}
                Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                    REMOTE_DROPPED.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }
    let _ = writer.flush();
}

fn rotated_path(path: &Path, index: usize) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{index}"));
    PathBuf::from(name)
}

/// Shift `.1..N` and keep exactly `rotations` previous files.
fn rotate(path: &Path, rotations: usize) -> std::io::Result<()> {
    if rotations == 0 {
        return std::fs::remove_file(path).or_else(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                Ok(())
            } else {
                Err(error)
            }
        });
    }
    let _ = std::fs::remove_file(rotated_path(path, rotations));
    for index in (1..rotations).rev() {
        let from = rotated_path(path, index);
        if from.exists() {
            let _ = std::fs::rename(&from, rotated_path(path, index + 1));
        }
    }
    match std::fs::rename(path, rotated_path(path, 1)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Retention is expressed in days, but the file count stays hard-bounded.
fn prune_rotated(path: &Path, retention_days: Option<u64>) {
    let Some(days) = retention_days else {
        return;
    };
    let cutoff = std::time::SystemTime::now()
        .checked_sub(Duration::from_secs(days.saturating_mul(86_400)))
        .unwrap_or(std::time::UNIX_EPOCH);
    for index in 1..=64 {
        let candidate = rotated_path(path, index);
        let Ok(metadata) = std::fs::metadata(&candidate) else {
            continue;
        };
        if metadata.modified().is_ok_and(|modified| modified < cutoff) {
            let _ = std::fs::remove_file(candidate);
        }
    }
}

fn reload_control(path: &Path) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return;
    };
    let mut control = control().write().unwrap();
    let mut changed = false;
    if let Some(level) = value.get("level").and_then(Value::as_str) {
        let next = match level.to_lowercase().as_str() {
            "off" => Level::Off,
            "operational" => Level::Operational,
            "extended" => Level::Extended,
            "full" => Level::Full,
            _ => control.level,
        };
        changed |= next != control.level;
        control.level = next;
    }
    if let Some(list) = value.get("ieee").and_then(Value::as_array) {
        let next: HashSet<String> = list
            .iter()
            .filter_map(Value::as_str)
            .map(|value| value.to_lowercase())
            .collect();
        changed |= next != control.ieee;
        control.ieee = next;
    }
    let until = value.get("until").and_then(Value::as_u64);
    changed |= until != control.until_ms;
    control.until_ms = until;
    drop(control);
    if changed {
        EXTENDED_EVENTS.store(0, Ordering::Relaxed);
    }
}

fn enabled(ieee: Option<&str>, needed: Level) -> bool {
    let control = control().read().unwrap();
    if control.level < needed || control.level == Level::Off {
        return false;
    }
    if control.until_ms.is_some_and(|until| until < now_ms()) {
        return false;
    }
    if needed >= Level::Extended {
        if max_extended_events() != 0
            && EXTENDED_EVENTS.load(Ordering::Relaxed) >= max_extended_events()
        {
            return false;
        }
        if control.level == Level::Full {
            return true;
        }
        return ieee.is_some_and(|ieee| control.ieee.contains(&ieee.to_lowercase()));
    }
    true
}

fn max_extended_events() -> u64 {
    static LIMIT: OnceLock<u64> = OnceLock::new();
    *LIMIT.get_or_init(|| {
        std::env::var("Z2M_DIAGNOSTICS_MAX_EXTENDED")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(200_000)
    })
}

fn active(ieee: &str, needed: Level) -> bool {
    enabled(Some(ieee), needed) && sink().is_some()
}

fn session() -> &'static str {
    SESSION.get_or_init(|| {
        std::env::var("Z2M_DIAGNOSTICS_SESSION")
            .unwrap_or_else(|_| format!("z2m-{}-{}", std::process::id(), now_ms()))
    })
}

fn emit(kind: &str, ieee: Option<&str>, needed: Level, fields: Value) {
    if !enabled(ieee, needed) {
        return;
    }
    if needed >= Level::Extended {
        EXTENDED_EVENTS.fetch_add(1, Ordering::Relaxed);
    }
    let Some(sink) = sink() else {
        return;
    };
    let mut value = match redact(fields) {
        Value::Object(map) => map,
        _ => return,
    };
    value
        .values_mut()
        .for_each(|field| *field = truncate(field.clone()));
    value.insert("at".to_owned(), json!(now_ms()));
    value.insert("type".to_owned(), json!(kind));
    value.insert("session".to_owned(), json!(session()));
    value.insert(
        "seq".to_owned(),
        json!(SEQUENCE.fetch_add(1, Ordering::Relaxed)),
    );
    if let Some(ieee) = ieee {
        value.insert("ieee".to_owned(), json!(ieee));
    }
    let line = match serde_json::to_string(&Value::Object(value)) {
        Ok(line) => line,
        Err(_) => return,
    };
    match sink.sender.try_send(line) {
        Ok(()) => {}
        Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
            sink.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Remove credentials/network secrets recursively before any output.
fn redact(value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| {
                    let normalized = key.to_lowercase();
                    if matches!(
                        normalized.as_str(),
                        "network_key"
                            | "networkkey"
                            | "network-key"
                            | "pan_key"
                            | "install_code"
                            | "link_key"
                            | "tc_key"
                            | "password"
                            | "passwd"
                            | "token"
                            | "access_token"
                            | "api_key"
                            | "private_key"
                            | "secret"
                            | "authorization"
                            | "mqtt_user"
                            | "mqtt_password"
                    ) {
                        (key, Value::String("<redacted>".to_owned()))
                    } else {
                        (key, redact(value))
                    }
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(redact).collect()),
        Value::String(text) => {
            if let Ok(parsed) = serde_json::from_str::<Value>(&text) {
                if parsed.is_object() || parsed.is_array() {
                    if let Ok(serialized) = serde_json::to_string(&redact(parsed)) {
                        return Value::String(serialized);
                    }
                }
            }
            Value::String(text)
        }
        other => other,
    }
}

fn truncate(value: Value) -> Value {
    const LIMIT: usize = 16 * 1024;
    match value {
        Value::String(text) if text.len() > LIMIT => {
            let mut end = LIMIT;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            Value::String(format!("{}…<truncated>", &text[..end]))
        }
        Value::Array(items) => Value::Array(items.into_iter().map(truncate).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| (key, truncate(value)))
                .collect(),
        ),
        other => other,
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Incoming ZCL/APS message after the adapter decoded it.
#[allow(clippy::too_many_arguments)]
pub fn frame(
    ieee: &str,
    endpoint: u8,
    cluster: &Value,
    message_type: &str,
    tsn: Option<u8>,
    manufacturer_code: Option<u16>,
    linkquality: u8,
    raw_data: &[u8],
    data: &Value,
) {
    if !active(ieee, Level::Operational) {
        return;
    }
    let mut fields = json!({
        "ieee": ieee,
        "endpoint": endpoint,
        "cluster": cluster,
        "messageType": message_type,
        "tsn": tsn,
        "manufacturerCode": manufacturer_code,
        "linkquality": linkquality,
    });
    if enabled(Some(ieee), Level::Extended) {
        fields["rawData"] = json!(hex(raw_data));
        fields["data"] = data.clone();
    }
    emit("frame", Some(ieee), Level::Operational, fields);
}

pub fn definition(ieee: &str, model: &str, vendor: &str) {
    emit(
        "definition",
        Some(ieee),
        Level::Operational,
        json!({"model": model, "vendor": vendor}),
    );
}

pub fn definition_identity(
    ieee: &str,
    file: Option<&str>,
    index: Option<u32>,
    model: &str,
    vendor: &str,
    white_label: bool,
    fingerprint: &Value,
) {
    emit(
        "definition_identity",
        Some(ieee),
        Level::Operational,
        json!({
            "file": file,
            "index": index,
            "model": model,
            "vendor": vendor,
            "whiteLabel": white_label,
            "fingerprint": fingerprint,
        }),
    );
}

pub fn decoded(ieee: &str, model: &str, cluster: &str, data: &Value) {
    emit(
        "decoded",
        Some(ieee),
        Level::Operational,
        json!({"model": model, "cluster": cluster, "data": data}),
    );
}

pub fn error(ieee: &str, stage: &str, message: &str) {
    emit(
        "error",
        Some(ieee),
        Level::Operational,
        json!({"stage": stage, "message": message}),
    );
}

pub fn publish(ieee: &str, name: &str, payload: &Value) {
    emit(
        "publish",
        Some(ieee),
        Level::Operational,
        json!({"name": name, "payload": payload}),
    );
}

pub fn host_request(device: &str, operation: &Value) {
    emit(
        "host_request",
        Some(device),
        Level::Extended,
        json!({"operation": operation}),
    );
}

pub fn host_result(device: &str, correlation: u64, result: &Value) {
    emit(
        "host_result",
        Some(device),
        Level::Extended,
        json!({"correlation": correlation, "result": result}),
    );
}

pub fn converter_call(ieee: &str, kind: &str, key: Option<&str>) {
    emit(
        "converter_call",
        Some(ieee),
        Level::Extended,
        json!({"kind": kind, "key": key}),
    );
}

pub fn health(payload: &Value) {
    emit("health", None, Level::Operational, payload.clone());
}

pub fn runtime_snapshot(payload: Value) {
    emit("runtime", None, Level::Operational, payload);
}

/// Process/bridge lifecycle: start, stop, panic, restart and crash recovery.
pub fn lifecycle(event: &str, payload: Value) {
    emit(
        "lifecycle",
        None,
        Level::Operational,
        json!({"event": event, "details": payload}),
    );
}

/// Coordinator/bridge state transitions (`bridge/state`, network parameters,
/// coordinator version). Secrets are stripped by `emit`.
pub fn bridge_state(state: &str, payload: Value) {
    emit(
        "bridge_state",
        None,
        Level::Operational,
        json!({"state": state, "details": payload}),
    );
}

/// Incoming MQTT command after authorization and before dispatch.
pub fn mqtt_in(topic: &str, payload: &str) {
    emit(
        "mqtt_in",
        None,
        Level::Operational,
        json!({"topic": topic, "payload": payload}),
    );
}

/// Outgoing MQTT publication accepted by the client queue.
pub fn mqtt_out(topic: &str, payload: &str, qos: u8, retain: bool) {
    emit(
        "mqtt_out",
        None,
        Level::Operational,
        json!({"topic": topic, "payload": payload, "qos": qos, "retain": retain}),
    );
}

/// MQTT connection lifecycle (`connected`, `disconnected`, `error`).
pub fn mqtt_state(state: &str, detail: &str) {
    emit(
        "mqtt_state",
        None,
        Level::Operational,
        json!({"state": state, "detail": detail}),
    );
}

/// Raw ZNP frame at the serial/TCP boundary. `direction` is `rx` or `tx`.
pub fn znp_frame(direction: &str, bytes: &[u8]) {
    emit(
        "znp_frame",
        None,
        Level::Full,
        json!({"direction": direction, "raw": hex(bytes)}),
    );
}

/// ZNP/ZDO request or response after the unpi frame was decoded.
pub fn znp_message(direction: &str, subsystem: &str, command: &str, payload: &Value) {
    emit(
        "znp_message",
        None,
        Level::Extended,
        json!({
            "direction": direction,
            "subsystem": subsystem,
            "command": command,
            "payload": payload,
        }),
    );
}

/// Install the diagnostics sink and a panic hook. Safe to call more than once;
/// the recorder is still disabled unless an environment path is configured.
pub fn init() {
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    INSTALLED.call_once(|| {
        let _ = sink();
        let default = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let location = info
                .location()
                .map(|location| format!("{}:{}", location.file(), location.line()))
                .unwrap_or_default();
            let message = info
                .payload()
                .downcast_ref::<&str>()
                .map(|value| (*value).to_owned())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic".to_owned());
            lifecycle("panic", json!({"message": message, "location": location}));
            default(info);
        }));
    });
}

/// Number of events dropped because the bounded queue was full.
pub fn dropped() -> u64 {
    DROPPED.load(Ordering::Relaxed)
        + sink()
            .map(|sink| sink.dropped.load(Ordering::Relaxed))
            .unwrap_or(0)
}

pub fn telemetry_dropped() -> u64 {
    REMOTE_DROPPED.load(Ordering::Relaxed)
        + sink()
            .map(|sink| sink.remote_dropped.load(Ordering::Relaxed))
            .unwrap_or(0)
}

pub fn diagnostics_written() -> u64 {
    WRITTEN.load(Ordering::Relaxed)
}

pub fn telemetry_shipped() -> u64 {
    SHIPPED.load(Ordering::Relaxed)
}

pub fn telemetry_failures() -> u64 {
    POST_FAILURES.load(Ordering::Relaxed)
}

/// Drop the oldest complete lines so the spool stays within `max` bytes.
///
/// Offsets are computed on the byte slice: a payload containing Cyrillic device
/// names can put the target offset inside a multi-byte character, and slicing
/// `str` there panics (`start byte index ... is not a char boundary`). Starting
/// after a newline keeps the retained text on a UTF-8 boundary.
fn trim_spool(payload: &str, max: u64) -> String {
    if payload.len() as u64 <= max {
        return payload.to_owned();
    }
    let keep = max as usize / 2;
    let target = payload.len().saturating_sub(keep);
    let start = payload.as_bytes()[target..]
        .iter()
        .position(|&byte| byte == b'\n')
        .map_or(payload.len(), |offset| target + offset + 1);
    payload[start..].to_owned()
}

fn shipper(config: Telemetry, receiver: Receiver<String>) {
    let mut batch = Vec::new();
    let mut bytes = 0usize;
    let mut last = std::time::Instant::now();
    let mut backoff = Duration::from_secs(1);
    loop {
        match receiver.recv_timeout(Duration::from_millis(500)) {
            Ok(line) => {
                bytes += line.len() + 1;
                batch.push(line);
                if bytes < 64 * 1024 && last.elapsed() < Duration::from_secs(5) {
                    continue;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if batch.is_empty() {
                    continue;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
        let mut payload = std::fs::read_to_string(&config.spool).unwrap_or_default();
        if !payload.is_empty() && !payload.ends_with('\n') {
            payload.push('\n');
        }
        for line in &batch {
            payload.push_str(line);
            payload.push('\n');
        }
        match post_ndjson(&config, &payload) {
            Ok(()) => {
                let _ = std::fs::remove_file(&config.spool);
                SHIPPED.fetch_add(batch.len() as u64, Ordering::Relaxed);
                batch.clear();
                bytes = 0;
                backoff = Duration::from_secs(1);
            }
            Err(error) => {
                let failures = POST_FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
                // One line per minute after the first failure; a log server
                // outage must not turn into local log spam.
                if failures == 1 || failures.is_multiple_of(60) {
                    eprintln!("diagnostics: telemetry post failed ({failures}): {error}");
                }
                // Bounded local spool: never fill the overlay, never block.
                payload = trim_spool(&payload, config.max_spool);
                let _ = std::fs::write(&config.spool, payload);
                batch.clear();
                bytes = 0;
                std::thread::sleep(backoff);
                backoff = (backoff * 2).min(Duration::from_secs(30));
            }
        }
        last = std::time::Instant::now();
    }
}

fn post_ndjson(config: &Telemetry, body: &str) -> Result<(), String> {
    let (host, port, path) = parse_https(&config.url)?;
    let address = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|error| error.to_string())?
        .next()
        .ok_or_else(|| "telemetry host has no address".to_owned())?;
    let socket = TcpStream::connect_timeout(&address, Duration::from_secs(10))
        .map_err(|error| error.to_string())?;
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .and_then(|_| socket.set_write_timeout(Some(Duration::from_secs(10))))
        .map_err(|error| error.to_string())?;
    let _ = rustls::crypto::CryptoProvider::install_default(rustls_rustcrypto::provider());
    let provider = std::sync::Arc::new(rustls_rustcrypto::provider());
    let mut roots = RootCertStore::empty();
    for cert in rustls_native_certs::load_native_certs().certs {
        let _ = roots.add(cert);
    }
    if let Some(ca) = &config.ca {
        let mut reader =
            std::io::BufReader::new(std::fs::File::open(ca).map_err(|error| error.to_string())?);
        for cert in rustls_pemfile::certs(&mut reader) {
            roots
                .add(cert.map_err(|error| error.to_string())?)
                .map_err(|error| error.to_string())?;
        }
    }
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| error.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let server = ServerName::try_from(host.clone()).map_err(|error| error.to_string())?;
    let connection = ClientConnection::new(std::sync::Arc::new(tls), server)
        .map_err(|error| error.to_string())?;
    let mut stream = StreamOwned::new(connection, socket);
    let authorization = if config.token.is_empty() {
        String::new()
    } else {
        format!("Authorization: Bearer {}\r\n", config.token)
    };
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/x-ndjson\r\n{authorization}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|error| error.to_string())?;
    let mut response = Vec::new();
    if let Err(error) = stream.read_to_end(&mut response) {
        // Python's ssl server and some proxies close the TCP socket without a
        // TLS close_notify. If a complete HTTP response was already received,
        // its status is authoritative; otherwise retry through the spool.
        if error.kind() != std::io::ErrorKind::UnexpectedEof {
            return Err(error.to_string());
        }
    }
    let text = String::from_utf8_lossy(&response);
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(0);
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(format!("telemetry HTTP {status}"))
    }
}

fn parse_https(url: &str) -> Result<(String, u16, String), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| "only https telemetry URLs are accepted".to_owned())?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !host.contains(']') => (
            host.to_owned(),
            port.parse().map_err(|_| "bad port".to_owned())?,
        ),
        _ => (authority.to_owned(), 443),
    };
    if host.is_empty() {
        return Err("empty telemetry host".to_owned());
    }
    Ok((host, port, format!("/{path}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_secrets_recursively() {
        let value = redact(json!({
            "network_key": "secret",
            "nested": {"password": "p", "keep": 1},
            "items": [{"token": "t"}]
        }));
        assert_eq!(value["network_key"], "<redacted>");
        assert_eq!(value["nested"]["password"], "<redacted>");
        assert_eq!(value["nested"]["keep"], 1);
        assert_eq!(value["items"][0]["token"], "<redacted>");
        let payload = redact(json!({"payload": r#"{"state":"ON","token":"t"}"#}));
        assert!(payload["payload"].as_str().unwrap().contains("<redacted>"));
        assert!(!payload["payload"]
            .as_str()
            .unwrap()
            .contains("\"token\":\"t\""));
    }

    #[test]
    fn only_https_is_accepted() {
        assert!(parse_https("https://example.test/v1/events").is_ok());
        assert!(parse_https("http://example.test/v1/events").is_err());
    }

    #[test]
    fn truncates_oversized_strings_without_breaking_utf8() {
        let text = "ж".repeat(10_000);
        match truncate(Value::String(text)) {
            Value::String(value) => {
                assert!(value.ends_with("<truncated>"));
                assert!(value.len() <= 16 * 1024 + 20);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn trims_spool_on_a_utf8_boundary() {
        let payload = format!("a\n{}\nb\n", "Ж".repeat(100));
        // 100 bytes of keep lands inside the two-byte 'Ж' block.
        let trimmed = trim_spool(&payload, 100);
        assert_eq!(trimmed, "b\n");
        assert_eq!(trim_spool("short\n", 100), "short\n");
        assert_eq!(trim_spool(&payload, payload.len() as u64), payload);
    }

    #[test]
    fn rotation_keeps_a_bounded_number_of_files() {
        let dir = std::env::temp_dir().join(format!("z2m-diag-rotate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("events.ndjson");
        for index in 0..5 {
            std::fs::write(&path, format!("line{index}")).unwrap();
            rotate(&path, 3).unwrap();
        }
        assert!(rotated_path(&path, 1).exists());
        assert!(rotated_path(&path, 2).exists());
        assert!(rotated_path(&path, 3).exists());
        assert!(!rotated_path(&path, 4).exists());
        assert_eq!(
            std::fs::read_to_string(rotated_path(&path, 3)).unwrap(),
            "line2"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
