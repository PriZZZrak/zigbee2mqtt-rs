use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::json;

use crate::config::Config;
use crate::env::{BridgeSnapshot, Clock, Environment, Event, Holder, ServiceAction};
use crate::model::DeviceInfo;

#[derive(Debug, Default)]
pub struct MockClock {
    now: AtomicU64,
}

impl MockClock {
    pub fn new(start_ms: u64) -> Arc<Self> {
        Arc::new(Self {
            now: AtomicU64::new(start_ms),
        })
    }

    pub fn advance(&self, duration: Duration) {
        self.now
            .fetch_add(duration.as_millis() as u64, Ordering::SeqCst);
    }
}

impl Clock for MockClock {
    fn now_ms(&self) -> u64 {
        self.now.load(Ordering::SeqCst)
    }

    fn sleep(&self, duration: Duration) {
        self.advance(duration);
    }
}

#[derive(Debug, Clone)]
pub enum Fault {
    RustCrash,
    NodeAppears,
    DiskLow(u64),
    BridgeOffline,
    HashesChange,
}

#[derive(Debug, Clone)]
pub enum Scripted {
    Publication {
        at_ms: u64,
        ieee: String,
        payload: serde_json::Value,
        retained: bool,
    },
    Raw {
        at_ms: u64,
        ieee: Option<String>,
        bytes: Vec<u8>,
        data: Option<serde_json::Value>,
    },
    EvidencePublish {
        at_ms: u64,
        ieee: String,
        payload: serde_json::Value,
    },
    Fault {
        at_ms: u64,
        fault: Fault,
    },
}

pub struct MockEnv {
    pub clock: Arc<MockClock>,
    pub node_alive: bool,
    pub rust_alive: bool,
    pub holders: Vec<Holder>,
    pub free_kb: u64,
    pub hashes: BTreeMap<String, String>,
    pub pan_id: u16,
    pub channel: u8,
    pub coordinator: String,
    pub script: Vec<Scripted>,
    applied: Vec<bool>,
    pub services: Vec<(String, String)>,
    bridge_state: Option<String>,
    bridge_state_at: u64,
    state_retained: bool,
    bridge_info_at: u64,
    bridge_devices_at: u64,
    pending_role: Option<&'static str>,
    pending_at: u64,
    pub devices: Vec<DeviceInfo>,
    /// Stop on the Rust service succeeds but the process keeps the port.
    pub rust_hung: bool,
    pub rss_kb: BTreeMap<u32, u64>,
}

impl MockEnv {
    pub fn new(clock: Arc<MockClock>, config: &Config) -> Self {
        let devices = vec![
            DeviceInfo {
                ieee_address: "0x00124b0024c2d400".to_owned(),
                model: "Coordinator".to_owned(),
                definition: None,
                friendly_name: Some("Coordinator".to_owned()),
            },
            DeviceInfo {
                ieee_address: config.sensor_ieee.clone(),
                model: "TS0601".to_owned(),
                definition: Some("SZ-T04".to_owned()),
                friendly_name: Some("Датчик температуры".to_owned()),
            },
        ];
        Self {
            clock,
            node_alive: true,
            rust_alive: false,
            holders: vec![Holder {
                pid: 100,
                command: config.node_process.clone(),
            }],
            free_kb: 64 * 1024,
            hashes: BTreeMap::from([
                ("configuration.yaml".to_owned(), "aaa".to_owned()),
                ("database.db".to_owned(), "bbb".to_owned()),
            ]),
            pan_id: config.expected_pan_id.unwrap_or(0x1a62),
            channel: config.expected_channel.unwrap_or(11),
            coordinator: "0x00124b0024c2d400".to_owned(),
            script: Vec::new(),
            applied: Vec::new(),
            services: Vec::new(),
            bridge_state: Some("online".to_owned()),
            bridge_state_at: 0,
            state_retained: true,
            bridge_info_at: 0,
            bridge_devices_at: 0,
            pending_role: None,
            pending_at: 0,
            devices,
            rust_hung: false,
            rss_kb: BTreeMap::new(),
        }
    }

    pub fn with_rss(mut self, pid: u32, rss_kb: u64) -> Self {
        self.rss_kb.insert(pid, rss_kb);
        self
    }

    pub fn script(mut self, events: Vec<Scripted>) -> Self {
        self.applied = vec![false; events.len()];
        self.script = events;
        self
    }

    pub fn with_free_kb(mut self, free_kb: u64) -> Self {
        self.free_kb = free_kb;
        self
    }

    pub fn with_rust_running(mut self, config: &Config) -> Self {
        self.node_alive = false;
        self.rust_alive = true;
        self.holders = vec![Holder {
            pid: 200,
            command: config.rust_process.clone(),
        }];
        self.bridge_state = Some("online".to_owned());
        self
    }

    fn apply_pending(&mut self) {
        let now = self.clock.now_ms();
        if now < self.pending_at {
            return;
        }
        match self.pending_role {
            Some("node") => {
                if self.node_alive && !self.holders.iter().any(|h| h.command.contains("index.js")) {
                    self.holders.push(Holder {
                        pid: 100,
                        command: "/opt/zigbee2mqtt/index.js".to_owned(),
                    });
                }
                self.bridge_state = Some("online".to_owned());
                self.bridge_state_at = self.pending_at;
                self.state_retained = false;
                self.bridge_info_at = self.pending_at;
                self.bridge_devices_at = self.pending_at;
            }
            Some("rust") => {
                self.bridge_state = Some("online".to_owned());
                self.bridge_state_at = self.pending_at;
                self.state_retained = false;
                self.bridge_info_at = self.pending_at;
                self.bridge_devices_at = self.pending_at;
            }
            _ => {}
        }
        self.pending_role = None;
    }

    fn apply_script(&mut self) {
        let now = self.clock.now_ms();
        for (index, item) in self.script.clone().into_iter().enumerate() {
            if self.applied[index] {
                continue;
            }
            let at = match &item {
                Scripted::Publication { at_ms, .. }
                | Scripted::EvidencePublish { at_ms, .. }
                | Scripted::Raw { at_ms, .. }
                | Scripted::Fault { at_ms, .. } => *at_ms,
            };
            if at > now {
                continue;
            }
            self.applied[index] = true;
            if let Scripted::Fault { fault, .. } = item {
                match fault {
                    Fault::RustCrash => {
                        self.rust_alive = false;
                        self.holders
                            .retain(|holder| !holder.command.contains("zigbee2mqtt-rs"));
                        self.bridge_state = Some("offline".to_owned());
                        self.bridge_state_at = now;
                        self.state_retained = false;
                    }
                    Fault::NodeAppears => {
                        self.node_alive = true;
                        self.holders.push(Holder {
                            pid: 101,
                            command: "/opt/zigbee2mqtt/index.js".to_owned(),
                        });
                    }
                    Fault::DiskLow(free) => self.free_kb = free,
                    Fault::BridgeOffline => {
                        self.bridge_state = Some("offline".to_owned());
                        self.bridge_state_at = now;
                        self.state_retained = false;
                    }
                    Fault::HashesChange => {
                        self.hashes
                            .insert("configuration.yaml".to_owned(), "changed".to_owned());
                    }
                }
            }
        }
    }
}

impl Environment for MockEnv {
    fn free_kb(&mut self) -> Result<u64, String> {
        Ok(self.free_kb)
    }

    fn config_hashes(&mut self) -> Result<BTreeMap<String, String>, String> {
        Ok(self.hashes.clone())
    }

    fn port_holders(&mut self) -> Result<Vec<Holder>, String> {
        Ok(self.holders.clone())
    }

    fn service(&mut self, action: ServiceAction, service: &str) -> Result<(), String> {
        self.services
            .push((action.as_str().to_owned(), service.to_owned()));
        match (action, service.contains("zigbee2mqtt-rs")) {
            (ServiceAction::Stop, true) => {
                self.rust_alive = false;
                self.holders
                    .retain(|holder| !holder.command.contains("zigbee2mqtt-rs"));
                self.bridge_state = Some("offline".to_owned());
                self.bridge_state_at = self.clock.now_ms();
            }
            (ServiceAction::Start, true) => {
                if !self.rust_alive {
                    self.rust_alive = true;
                    self.holders.push(Holder {
                        pid: 200,
                        command: "/usr/bin/zigbee2mqtt-rs".to_owned(),
                    });
                    self.pending_role = Some("rust");
                    self.pending_at = self.clock.now_ms() + 500;
                }
            }
            (ServiceAction::Stop, false) => {
                self.node_alive = false;
                self.holders
                    .retain(|holder| !holder.command.contains("index.js"));
                self.bridge_state = Some("offline".to_owned());
                self.bridge_state_at = self.clock.now_ms();
            }
            (ServiceAction::Start, false) => {
                if !self.node_alive {
                    self.node_alive = true;
                    self.holders.push(Holder {
                        pid: 100,
                        command: "/opt/zigbee2mqtt/index.js".to_owned(),
                    });
                    self.pending_role = Some("node");
                    self.pending_at = self.clock.now_ms() + 500;
                }
            }
        }
        Ok(())
    }

    fn bridge(&mut self) -> Result<BridgeSnapshot, String> {
        self.apply_pending();
        Ok(BridgeSnapshot {
            state: self.bridge_state.clone(),
            state_at_ms: self.bridge_state_at,
            state_retained: self.state_retained,
            coordinator_ieee: Some(self.coordinator.clone()),
            pan_id: Some(self.pan_id),
            channel: Some(self.channel),
            info_at_ms: self.bridge_info_at,
            devices: self.devices.clone(),
            devices_at_ms: self.bridge_devices_at,
        })
    }

    fn drain_events(&mut self) -> Result<Vec<Event>, String> {
        self.apply_script();
        let now = self.clock.now_ms();
        let mut events = Vec::new();
        for item in &self.script {
            match item {
                Scripted::Publication {
                    at_ms,
                    ieee,
                    payload,
                    retained,
                } if *at_ms <= now => {
                    events.push(Event::Publication {
                        at_ms: *at_ms,
                        ieee: ieee.clone(),
                        payload: payload.clone(),
                        retained: *retained,
                    });
                }
                Scripted::EvidencePublish {
                    at_ms,
                    ieee,
                    payload,
                } if *at_ms <= now => {
                    events.push(Event::EvidencePublish {
                        at_ms: *at_ms,
                        ieee: ieee.clone(),
                        payload: payload.clone(),
                    });
                }
                Scripted::Raw {
                    at_ms,
                    ieee,
                    bytes,
                    data,
                } if *at_ms <= now => events.push(Event::Raw {
                    at_ms: *at_ms,
                    ieee: ieee.clone(),
                    endpoint: Some(1),
                    cluster: None,
                    message_type: Some("attributeReport".to_owned()),
                    tsn: None,
                    manufacturer_code: None,
                    bytes: bytes.clone(),
                    data: data.clone(),
                }),
                _ => {}
            }
        }
        // Scripted events are emitted only once; clear them after the applied
        // pass so virtual time cannot duplicate reports.
        self.script.retain(|item| match item {
            Scripted::Publication { at_ms, .. }
            | Scripted::EvidencePublish { at_ms, .. }
            | Scripted::Raw { at_ms, .. } => *at_ms > now,
            Scripted::Fault { at_ms, .. } => *at_ms > now,
        });
        self.applied = vec![false; self.script.len()];
        Ok(events)
    }

    fn process_rss_kb(&self, pid: u32) -> Option<u64> {
        self.rss_kb.get(&pid).copied()
    }

    fn kill(&mut self, pid: u32, _force: bool) -> Result<(), String> {
        self.holders.retain(|holder| holder.pid != pid);
        if !self
            .holders
            .iter()
            .any(|holder| holder.command.contains("zigbee2mqtt-rs"))
        {
            self.rust_alive = false;
        }
        Ok(())
    }
}

pub fn publication(at_ms: u64, ieee: &str, temperature: f64, humidity: f64) -> Scripted {
    Scripted::Publication {
        at_ms,
        ieee: ieee.to_owned(),
        retained: false,
        payload: json!({
            "temperature": temperature,
            "humidity": humidity,
            "battery": 35,
            "linkquality": 163
        }),
    }
}

pub fn retained_publication(at_ms: u64, ieee: &str, temperature: f64, humidity: f64) -> Scripted {
    Scripted::Publication {
        at_ms,
        ieee: ieee.to_owned(),
        retained: true,
        payload: json!({
            "temperature": temperature,
            "humidity": humidity,
            "battery": 35,
            "linkquality": 163
        }),
    }
}

pub fn raw(at_ms: u64, ieee: &str, bytes: &[u8]) -> Scripted {
    Scripted::Raw {
        at_ms,
        ieee: Some(ieee.to_owned()),
        bytes: bytes.to_vec(),
        data: None,
    }
}

pub fn fault(at_ms: u64, fault: Fault) -> Scripted {
    Scripted::Fault { at_ms, fault }
}

pub fn sensor_measurement(at_ms: u64, ieee: &str, bytes: &[u8]) -> Scripted {
    Scripted::Raw {
        at_ms,
        ieee: Some(ieee.to_owned()),
        bytes: bytes.to_vec(),
        data: Some(json!({
            "dpValues": [
                {"dp": 1, "datatype": 2, "data": [0, 0, 0, 254]},
                {"dp": 2, "datatype": 2, "data": [0, 0, 0, 33]}
            ]
        })),
    }
}

pub fn bridge_publish(at_ms: u64, ieee: &str, temperature: f64, humidity: f64) -> Scripted {
    Scripted::EvidencePublish {
        at_ms,
        ieee: ieee.to_owned(),
        payload: json!({
            "temperature": temperature,
            "humidity": humidity,
            "battery": 35
        }),
    }
}

pub fn bridge_publish_without_report(at_ms: u64, ieee: &str) -> Scripted {
    Scripted::EvidencePublish {
        at_ms,
        ieee: ieee.to_owned(),
        payload: json!({"max_humidity": 60}),
    }
}

pub fn raw_unknown_ieee(at_ms: u64, bytes: &[u8]) -> Scripted {
    Scripted::Raw {
        at_ms,
        ieee: None,
        bytes: bytes.to_vec(),
        data: None,
    }
}
