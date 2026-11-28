//! Opt-in HIL evidence recorder.
//!
//! Enabled only when `Z2M_HIL_EVIDENCE` names a file. Every event is queued to
//! a bounded background writer, so the bridge event loop never performs file
//! I/O or blocks on a full disk. Lines are NDJSON with an epoch-millisecond
//! `at` field; the Session Runner reads the same file as its raw ZCL source.
//!
//! Nothing is recorded unless the environment variable is set. The recorder
//! does not alter converter, Zigbee or MQTT behavior.

use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender, TrySendError};
use std::sync::OnceLock;

use serde_json::{json, Value};

struct Sink {
    sender: SyncSender<String>,
    dropped: AtomicU64,
}

static SINK: OnceLock<Option<Sink>> = OnceLock::new();

fn sink() -> Option<&'static Sink> {
    SINK.get_or_init(|| {
        let path = std::env::var_os("Z2M_HIL_EVIDENCE")?;
        if path.is_empty() {
            return None;
        }
        let path = PathBuf::from(path);
        let max_bytes = std::env::var("Z2M_HIL_EVIDENCE_MAX")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(32 * 1024 * 1024);
        let (sender, receiver) = sync_channel::<String>(4096);
        std::thread::Builder::new()
            .name("hil-evidence".to_owned())
            .spawn(move || writer(path, max_bytes, receiver))
            .ok()?;
        Some(Sink {
            sender,
            dropped: AtomicU64::new(0),
        })
    })
    .as_ref()
}

fn writer(path: PathBuf, max_bytes: u64, receiver: std::sync::mpsc::Receiver<String>) {
    let rotated = path.with_extension("ndjson.1");
    let mut file = match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        Ok(file) => file,
        Err(error) => {
            eprintln!("hil-evidence: cannot open {}: {error}", path.display());
            return;
        }
    };
    let mut bytes = file.metadata().map(|metadata| metadata.len()).unwrap_or(0);
    let mut writer = BufWriter::new(file);
    for line in receiver {
        let line_bytes = line.len() as u64 + 1;
        if bytes.saturating_add(line_bytes) > max_bytes {
            let _ = writer.flush();
            let _ = std::fs::rename(&path, &rotated);
            let Ok(next) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
            else {
                eprintln!("hil-evidence: cannot rotate {}", path.display());
                return;
            };
            writer = BufWriter::new(next);
            bytes = 0;
        }
        if writeln!(writer, "{line}").is_err() {
            return;
        }
        let _ = writer.flush();
        bytes = bytes.saturating_add(line_bytes);
    }
    let _ = writer.flush();
}

fn emit(kind: &str, fields: Value) {
    let Some(sink) = sink() else {
        return;
    };
    let mut value = match fields {
        Value::Object(map) => map,
        _ => return,
    };
    value.insert("at".to_owned(), json!(now_ms()));
    value.insert("type".to_owned(), json!(kind));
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
    raw_data: &[u8],
    data: &Value,
) {
    emit(
        "frame",
        json!({
            "ieee": ieee,
            "endpoint": endpoint,
            "cluster": cluster,
            "messageType": message_type,
            "tsn": tsn,
            "manufacturerCode": manufacturer_code,
            "rawData": hex(raw_data),
            "data": data,
        }),
    );
}

/// Definition selected for the device before converter execution.
pub fn definition(ieee: &str, model: &str, vendor: &str) {
    emit(
        "definition",
        json!({"ieee": ieee, "model": model, "vendor": vendor}),
    );
}

/// Merged state produced by fromZigbee for one message.
pub fn decoded(ieee: &str, model: &str, cluster: &str, data: &Value) {
    emit(
        "decoded",
        json!({"ieee": ieee, "model": model, "cluster": cluster, "data": data}),
    );
}

/// Converter/transport error with the stage that produced it.
pub fn error(ieee: &str, stage: &str, message: &str) {
    emit(
        "error",
        json!({"ieee": ieee, "stage": stage, "message": message}),
    );
}

/// Fresh bridge publication (before/at MQTT publish).
pub fn publish(ieee: &str, name: &str, payload: &Value) {
    emit(
        "publish",
        json!({"ieee": ieee, "name": name, "payload": payload}),
    );
}

/// Number of events dropped because the bounded queue was full.
pub fn dropped() -> u64 {
    sink()
        .map(|sink| sink.dropped.load(Ordering::Relaxed))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_frame_definition_decode_publish_and_error() {
        let path = std::env::temp_dir().join(format!(
            "z2m-hil-evidence-{}-{}.ndjson",
            std::process::id(),
            now_ms()
        ));
        let _ = std::fs::remove_file(&path);
        std::env::set_var("Z2M_HIL_EVIDENCE", &path);
        frame(
            "0xa4c13887bf43cc0f",
            1,
            &json!("manuSpecificTuya"),
            "commandDataReport",
            Some(7),
            Some(0x7777),
            &[0x18, 0x01],
            &json!({"dpValues": []}),
        );
        definition("0xa4c13887bf43cc0f", "SZ-T04", "Nous");
        decoded(
            "0xa4c13887bf43cc0f",
            "SZ-T04",
            "manuSpecificTuya",
            &json!({"temperature": 25.4}),
        );
        publish(
            "0xa4c13887bf43cc0f",
            "Датчик температуры",
            &json!({"temperature": 25.4}),
        );
        error("0xa4c13887bf43cc0f", "fromZigbee", "boom");
        for _ in 0..50 {
            if std::fs::metadata(&path)
                .map(|metadata| metadata.len() > 0)
                .unwrap_or(false)
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"type\":\"frame\""), "{text}");
        assert!(text.contains("\"manufacturerCode\":30583"), "{text}");
        assert!(text.contains("\"type\":\"decoded\""), "{text}");
        assert!(text.contains("\"type\":\"publish\""), "{text}");
        assert!(text.contains("\"stage\":\"fromZigbee\""), "{text}");
        let _ = std::fs::remove_file(path);
    }
}
