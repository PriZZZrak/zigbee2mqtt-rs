use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::model::DeviceInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceAction {
    Stop,
    Start,
}

impl ServiceAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stop => "stop",
            Self::Start => "start",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Holder {
    pub pid: u32,
    pub command: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BridgeSnapshot {
    pub state: Option<String>,
    pub state_at_ms: u64,
    #[serde(default)]
    pub state_retained: bool,
    pub coordinator_ieee: Option<String>,
    pub pan_id: Option<u16>,
    pub channel: Option<u8>,
    pub info_at_ms: u64,
    pub devices: Vec<DeviceInfo>,
    pub devices_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Event {
    /// Raw ZCL frame captured before decoding.
    Raw {
        at_ms: u64,
        ieee: Option<String>,
        endpoint: Option<u8>,
        cluster: Option<serde_json::Value>,
        message_type: Option<String>,
        tsn: Option<u8>,
        manufacturer_code: Option<u16>,
        bytes: Vec<u8>,
        /// Decoded ZCL payload (Tuya DP values, attributes) when available.
        data: Option<serde_json::Value>,
    },
    /// Converter-origin publish evidence emitted by the bridge before MQTT.
    /// This distinguishes a real fromZigbee result from a cached-state replay.
    EvidencePublish {
        at_ms: u64,
        ieee: String,
        payload: serde_json::Value,
    },
    /// Successfully decoded device state published on MQTT.
    Publication {
        at_ms: u64,
        ieee: String,
        payload: serde_json::Value,
        /// `true` only for an MQTT retained replay, never for a live publish.
        retained: bool,
    },
}

pub trait Environment {
    fn free_kb(&mut self) -> Result<u64, String>;
    fn config_hashes(&mut self) -> Result<BTreeMap<String, String>, String>;
    fn port_holders(&mut self) -> Result<Vec<Holder>, String>;
    fn service(&mut self, action: ServiceAction, service: &str) -> Result<(), String>;
    fn bridge(&mut self) -> Result<BridgeSnapshot, String>;
    fn drain_events(&mut self) -> Result<Vec<Event>, String>;
    /// Stop a process that still owns the serial port after the service stop
    /// did not release it. Only PIDs already identified as port holders are
    /// passed here.
    fn kill(&mut self, pid: u32, force: bool) -> Result<(), String>;

    /// Events dropped by bounded internal queues. A non-zero value means the
    /// evidence stream was incomplete.
    fn dropped_events(&self) -> u64 {
        0
    }

    fn process_rss_kb(&self, _pid: u32) -> Option<u64> {
        None
    }
}

pub trait Clock {
    fn now_ms(&self) -> u64;
    fn sleep(&self, duration: Duration);
}

#[derive(Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis() as u64)
            .unwrap_or(0)
    }

    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

impl<T: Clock + ?Sized> Clock for std::sync::Arc<T> {
    fn now_ms(&self) -> u64 {
        (**self).now_ms()
    }

    fn sleep(&self, duration: Duration) {
        (**self).sleep(duration)
    }
}

impl<T: Clock + ?Sized> Clock for &T {
    fn now_ms(&self) -> u64 {
        (**self).now_ms()
    }

    fn sleep(&self, duration: Duration) {
        (**self).sleep(duration)
    }
}
