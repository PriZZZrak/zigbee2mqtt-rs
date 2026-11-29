use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::Value;

use crate::config::Config;
use crate::env::{BridgeSnapshot, Environment, Event, Holder, ServiceAction};
use crate::model::DeviceInfo;

/// Bounded in-process queue. `drain` is called every poll; the cap protects
/// the process if MQTT bursts faster than the runner consumes.
pub(crate) struct EventBuffer {
    events: Vec<Event>,
    capacity: usize,
    dropped: u64,
}

impl EventBuffer {
    fn new(capacity: usize) -> Self {
        Self {
            events: Vec::new(),
            capacity: capacity.max(1),
            dropped: 0,
        }
    }

    fn push(&mut self, event: Event) {
        if self.events.len() >= self.capacity {
            self.events.remove(0);
            self.dropped = self.dropped.saturating_add(1);
        }
        self.events.push(event);
    }

    fn drain(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    fn dropped(&self) -> u64 {
        self.dropped
    }
}

pub struct SystemEnv {
    config: Config,
    capture: Option<Child>,
    lines: Option<Receiver<String>>,
    bridge: Arc<Mutex<BridgeSnapshot>>,
    events: Arc<Mutex<EventBuffer>>,
    raw_offset: u64,
}

impl SystemEnv {
    pub fn new(config: Config) -> Result<Self, String> {
        let bridge = Arc::new(Mutex::new(BridgeSnapshot::default()));
        let events = Arc::new(Mutex::new(EventBuffer::new(8192)));
        let (child, lines) = spawn_capture(&config)?;
        Ok(Self {
            config,
            capture: Some(child),
            lines: Some(lines),
            bridge,
            events,
            raw_offset: 0,
        })
    }

    fn parse_capture_line(&self, line: &str) {
        let Some((topic, payload, retained)) = split_capture(line) else {
            return;
        };
        let now = now_ms();
        let relative = topic.strip_prefix(&format!("{}/", self.config.base_topic));
        let Some(relative) = relative else {
            return;
        };
        match relative {
            "bridge/state" => {
                if let Ok(value) = serde_json::from_str::<Value>(payload)
                    && let Some(state) = value.get("state").and_then(Value::as_str)
                {
                    let mut bridge = self.bridge.lock().unwrap();
                    bridge.state = Some(state.to_owned());
                    bridge.state_at_ms = now;
                    bridge.state_retained = retained;
                }
            }
            "bridge/info" => {
                if let Ok(value) = serde_json::from_str::<Value>(payload) {
                    let mut bridge = self.bridge.lock().unwrap();
                    bridge.coordinator_ieee = value
                        .get("coordinator")
                        .and_then(|coordinator| coordinator.get("ieee_address"))
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    if let Some(network) = value.get("network") {
                        bridge.pan_id = network
                            .get("pan_id")
                            .and_then(Value::as_u64)
                            .map(|value| value as u16);
                        bridge.channel = network
                            .get("channel")
                            .and_then(Value::as_u64)
                            .map(|value| value as u8);
                    }
                    bridge.info_at_ms = now;
                }
            }
            "bridge/devices" => {
                if let Ok(value) = serde_json::from_str::<Value>(payload)
                    && let Some(array) = value.as_array()
                {
                    let parsed: Vec<DeviceInfo> = array
                        .iter()
                        .filter_map(|entry| {
                            Some(DeviceInfo {
                                ieee_address: entry.get("ieee_address")?.as_str()?.to_owned(),
                                model: entry
                                    .get("model_id")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default()
                                    .to_owned(),
                                definition: entry
                                    .get("definition")
                                    .and_then(|definition| definition.get("model"))
                                    .and_then(Value::as_str)
                                    .map(str::to_owned),
                                friendly_name: entry
                                    .get("friendly_name")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned),
                            })
                        })
                        .collect();
                    let mut bridge = self.bridge.lock().unwrap();
                    bridge.devices = parsed;
                    bridge.devices_at_ms = now;
                }
            }
            _ if relative.starts_with("bridge/") => {}
            friendly => {
                let Ok(payload) = serde_json::from_str::<Value>(payload) else {
                    return;
                };
                if !payload.is_object() {
                    return;
                }
                let ieee = self
                    .bridge
                    .lock()
                    .unwrap()
                    .devices
                    .iter()
                    .find(|device| device.friendly_name.as_deref() == Some(friendly))
                    .map(|device| device.ieee_address.clone())
                    .unwrap_or_else(|| friendly.to_owned());
                self.events.lock().unwrap().push(Event::Publication {
                    at_ms: now,
                    ieee,
                    payload,
                    retained,
                });
            }
        }
    }

    fn drain_capture(&mut self) {
        let Some(lines) = &self.lines else {
            return;
        };
        loop {
            match lines.try_recv() {
                Ok(line) => self.parse_capture_line(&line),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.lines = None;
                    break;
                }
            }
        }
    }

    fn drain_raw_source(&mut self) {
        let Some(path) = &self.config.raw_source else {
            return;
        };
        let Ok(mut file) = std::fs::File::open(path) else {
            return;
        };
        if file.seek(SeekFrom::Start(self.raw_offset)).is_err() {
            return;
        }
        let mut reader = BufReader::new(file);
        let mut line = String::new();
        while let Ok(read) = reader.read_line(&mut line) {
            if read == 0 {
                break;
            }
            self.raw_offset += read as u64;
            let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
                line.clear();
                continue;
            };
            let kind = value.get("type").and_then(Value::as_str).unwrap_or("frame");
            let Some(at) = value.get("at").and_then(Value::as_u64) else {
                line.clear();
                continue;
            };
            let ieee = value.get("ieee").and_then(Value::as_str).map(str::to_owned);
            match kind {
                "publish" => {
                    if let (Some(ieee), Some(payload)) =
                        (ieee, value.get("payload").cloned().filter(Value::is_object))
                    {
                        self.events.lock().unwrap().push(Event::EvidencePublish {
                            at_ms: at,
                            ieee,
                            payload,
                        });
                    }
                }
                "frame" => {
                    let bytes = value
                        .get("bytes")
                        .or_else(|| value.get("rawData"))
                        .and_then(Value::as_str)
                        .map(|hex| {
                            (0..hex.len() / 2)
                                .filter_map(|index| {
                                    u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).ok()
                                })
                                .collect::<Vec<u8>>()
                        })
                        .unwrap_or_default();
                    self.events.lock().unwrap().push(Event::Raw {
                        at_ms: at,
                        ieee,
                        endpoint: value
                            .get("endpoint")
                            .and_then(Value::as_u64)
                            .map(|value| value as u8),
                        cluster: value.get("cluster").cloned(),
                        message_type: value
                            .get("messageType")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        tsn: value
                            .get("tsn")
                            .and_then(Value::as_u64)
                            .map(|value| value as u8),
                        manufacturer_code: value
                            .get("manufacturerCode")
                            .and_then(Value::as_u64)
                            .map(|value| value as u16),
                        bytes,
                        data: value.get("data").cloned().filter(Value::is_object),
                    });
                }
                // definition/decoded/error are diagnostics; they are not
                // RX reports and must not increment raw counters.
                _ => {}
            }
            line.clear();
        }
    }
}

impl Environment for SystemEnv {
    fn free_kb(&mut self) -> Result<u64, String> {
        let output = Command::new("df")
            .arg("-k")
            .arg(&self.config.free_path)
            .output()
            .map_err(|error| format!("df: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "df failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let line = text
            .lines()
            .last()
            .ok_or_else(|| "df produced no output".to_owned())?;
        let fields: Vec<&str> = line.split_whitespace().collect();
        let available = fields
            .get(3)
            .ok_or_else(|| format!("unexpected df output: {line}"))?;
        available
            .parse::<u64>()
            .map_err(|error| format!("parse df available '{available}': {error}"))
    }

    fn config_hashes(&mut self) -> Result<BTreeMap<String, String>, String> {
        let mut hashes = BTreeMap::new();
        for name in [
            "configuration.yaml",
            "database.db",
            "state.json",
            "coordinator_backup.json",
        ] {
            let path = self.config.node_data_dir.join(name);
            let hash = if path.is_file() {
                let output = Command::new("sha256sum")
                    .arg(&path)
                    .output()
                    .map_err(|error| format!("sha256sum {}: {error}", path.display()))?;
                if !output.status.success() {
                    return Err(format!("sha256sum failed for {}", path.display()));
                }
                let text = String::from_utf8_lossy(&output.stdout);
                text.split_whitespace()
                    .next()
                    .unwrap_or("missing")
                    .to_owned()
            } else {
                "missing".to_owned()
            };
            hashes.insert(name.to_owned(), hash);
        }
        Ok(hashes)
    }

    fn port_holders(&mut self) -> Result<Vec<Holder>, String> {
        let target = std::fs::canonicalize(&self.config.serial_port)
            .unwrap_or_else(|_| PathBuf::from(&self.config.serial_port));
        let mut holders = Vec::new();
        let entries = std::fs::read_dir("/proc").map_err(|error| format!("/proc: {error}"))?;
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(pid) = name.to_str().and_then(|value| value.parse::<u32>().ok()) else {
                continue;
            };
            let fd_dir = entry.path().join("fd");
            let Ok(files) = std::fs::read_dir(&fd_dir) else {
                continue;
            };
            let mut holds = false;
            for file in files.flatten() {
                if let Ok(link) = std::fs::read_link(file.path()) {
                    let canonical = std::fs::canonicalize(&link).unwrap_or_else(|_| link.clone());
                    if canonical == target || link == Path::new(&self.config.serial_port) {
                        holds = true;
                        break;
                    }
                }
            }
            if !holds {
                continue;
            }
            let command = std::fs::read(entry.path().join("cmdline"))
                .map(|bytes| {
                    bytes
                        .split(|byte| *byte == 0)
                        .filter(|part| !part.is_empty())
                        .map(|part| String::from_utf8_lossy(part).to_string())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_else(|_| format!("pid {pid}"));
            holders.push(Holder { pid, command });
        }
        Ok(holders)
    }

    fn service(&mut self, action: ServiceAction, service: &str) -> Result<(), String> {
        let output = Command::new(service)
            .arg(action.as_str())
            .output()
            .map_err(|error| format!("{service} {}: {error}", action.as_str()))?;
        if !output.status.success() {
            return Err(format!(
                "{service} {} failed: {}",
                action.as_str(),
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(())
    }

    fn bridge(&mut self) -> Result<BridgeSnapshot, String> {
        self.drain_capture();
        Ok(self.bridge.lock().unwrap().clone())
    }

    fn drain_events(&mut self) -> Result<Vec<Event>, String> {
        if let Some(child) = self.capture.as_mut()
            && let Ok(Some(status)) = child.try_wait()
        {
            return Err(format!("MQTT capture stopped ({status})"));
        }
        if self.lines.is_none() && self.capture.is_some() {
            return Err("MQTT capture stream disconnected".to_owned());
        }
        // Preserve causal order: bridge evidence is written before the MQTT
        // publish, so feed it to the state machine first.
        self.drain_raw_source();
        self.drain_capture();
        Ok(self.events.lock().unwrap().drain())
    }

    fn process_rss_kb(&self, pid: u32) -> Option<u64> {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
        for line in status.lines() {
            if let Some(value) = line.strip_prefix("VmRSS:") {
                return value.split_whitespace().next().and_then(|v| v.parse().ok());
            }
        }
        None
    }

    fn dropped_events(&self) -> u64 {
        self.events.lock().unwrap().dropped()
    }

    fn kill(&mut self, pid: u32, force: bool) -> Result<(), String> {
        let signal = if force { "-9" } else { "-15" };
        let output = Command::new("kill")
            .arg(signal)
            .arg(pid.to_string())
            .output()
            .map_err(|error| format!("kill {signal} {pid}: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "kill {signal} {pid} failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(())
    }
}

impl Drop for SystemEnv {
    fn drop(&mut self) {
        if let Some(mut child) = self.capture.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn spawn_capture(config: &Config) -> Result<(Child, Receiver<String>), String> {
    let topic = format!("{}/#", config.base_topic);
    let mut child = Command::new("mosquitto_sub")
        .arg("-h")
        .arg(&config.mqtt_host)
        .arg("-t")
        .arg(topic)
        .arg("-F")
        .arg("%t\t%r\t%p")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("mosquitto_sub: {error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "mosquitto_sub has no stdout".to_owned())?;
    // Bounded: a stalled runner backpressures mosquitto_sub instead of
    // growing an unbounded in-memory channel.
    let (sender, receiver) = mpsc::sync_channel(1024);
    thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    Ok((child, receiver))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

/// Parse `mosquitto_sub -F '%t\t%r\t%p'` output without confusing a payload
/// containing spaces or tabs.
fn split_capture(line: &str) -> Option<(&str, &str, bool)> {
    let mut parts = line.splitn(3, '\t');
    let (topic, retained, payload) = (parts.next()?, parts.next()?, parts.next()?);
    Some((topic, payload, retained.trim() == "1"))
}

#[cfg(test)]
mod tests {
    use super::split_capture;

    #[test]
    fn capture_format_distinguishes_retained_and_live() {
        assert_eq!(
            split_capture("zigbee2mqtt/Датчик температуры\t1\t{\"temperature\":25.4}"),
            Some((
                "zigbee2mqtt/Датчик температуры",
                "{\"temperature\":25.4}",
                true
            ))
        );
        assert_eq!(
            split_capture("zigbee2mqtt/Датчик температуры\t0\t{\"temperature\":25.4}"),
            Some((
                "zigbee2mqtt/Датчик температуры",
                "{\"temperature\":25.4}",
                false
            ))
        );
        assert_eq!(split_capture("no tabs"), None);
    }
}

#[cfg(test)]
mod buffer_tests {
    use super::EventBuffer;
    use crate::env::Event;

    #[test]
    fn event_buffer_is_bounded_and_counts_drops() {
        let mut buffer = EventBuffer::new(2);
        for index in 0..5 {
            buffer.push(Event::Raw {
                at_ms: index,
                ieee: None,
                endpoint: None,
                cluster: None,
                message_type: None,
                tsn: None,
                manufacturer_code: None,
                bytes: Vec::new(),
                data: None,
            });
        }
        assert_eq!(buffer.dropped(), 3);
        let drained = buffer.drain();
        assert_eq!(drained.len(), 2);
        assert!(buffer.drain().is_empty());
    }
}
