use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::Config;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "UPPERCASE")]
pub enum Verdict {
    Pass,
    Fail,
    Inconclusive,
    /// The MQTT path was observed, but the RX->decode loss check needs a raw
    /// ZCL capture that was not available.
    Limited,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum DataQuality {
    /// Raw ZCL capture and MQTT capture were both available.
    Full,
    /// Only MQTT was captured; incoming Zigbee events are unknown.
    MqttOnly,
    /// Neither a raw sensor report nor a sensor publication was observed.
    #[default]
    Insufficient,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeviceInfo {
    pub ieee_address: String,
    pub model: String,
    pub definition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub friendly_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Latency {
    pub samples: u64,
    pub min_ms: u64,
    pub median_ms: u64,
    pub max_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RollbackStatus {
    pub attempted: bool,
    pub node_online: bool,
    pub coordinator_ok: bool,
    pub config_unchanged: bool,
    pub port_owner: Option<String>,
    pub ok: bool,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionReport {
    pub session_id: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    /// Actual wall-clock duration of the observation phase.
    pub duration_s: u64,
    /// Requested observation window from the configuration.
    pub configured_duration_s: u64,
    pub devices: Vec<DeviceInfo>,
    /// All raw ZCL frames consumed from the capture source.
    pub raw_rx_total: u64,
    /// Raw frames from the target sensor that are report/response candidates.
    pub raw_rx_sensor: u64,
    /// Sensor raw reports that produced a fresh sensor MQTT publication.
    pub decoded_events: u64,
    /// Fresh, non-retained MQTT publications for any device.
    pub mqtt_publications_total: u64,
    /// Fresh, non-retained MQTT publications for the target sensor.
    pub mqtt_publications_sensor: u64,
    /// Target-sensor bridge publish evidence (converter-origin).
    pub bridge_publishes_sensor: u64,
    /// Live MQTT publications ignored because no bridge publish evidence
    /// backed them (startup cache/old Node value).
    pub cached_publications_ignored: u64,
    /// Retained MQTT messages ignored as Node/session baseline.
    pub retained_ignored: u64,
    /// Events dropped by bounded internal queues.
    pub internal_drops: u64,
    /// `raw_rx_sensor - decoded_events` when raw capture exists; `None`
    /// without raw capture (losses are unknown, not zero).
    pub losses: Option<u64>,
    pub data_quality: DataQuality,
    pub first_temperature_at: Option<String>,
    pub first_humidity_at: Option<String>,
    pub latency_ms: Option<Latency>,
    pub raw_frames: u64,
    pub errors: Vec<String>,
    pub rollback: RollbackStatus,
    pub verdict: Verdict,
    pub notes: Vec<String>,
}

impl SessionReport {
    pub fn empty(config: &Config) -> Self {
        Self {
            session_id: config.session_id.clone(),
            started_at: String::new(),
            ended_at: None,
            duration_s: 0,
            configured_duration_s: config.duration_s,
            devices: Vec::new(),
            raw_rx_total: 0,
            raw_rx_sensor: 0,
            decoded_events: 0,
            mqtt_publications_total: 0,
            mqtt_publications_sensor: 0,
            bridge_publishes_sensor: 0,
            cached_publications_ignored: 0,
            retained_ignored: 0,
            internal_drops: 0,
            losses: None,
            data_quality: DataQuality::Insufficient,
            first_temperature_at: None,
            first_humidity_at: None,
            latency_ms: None,
            raw_frames: 0,
            errors: Vec::new(),
            rollback: RollbackStatus::default(),
            verdict: Verdict::Inconclusive,
            notes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Preflight,
    StoppingNode,
    StartingRust,
    Running,
    RollingBack,
    Done,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionState {
    pub session_id: String,
    pub phase: Phase,
    pub started_ms: u64,
    pub deadline_ms: u64,
    pub baseline_hashes: BTreeMap<String, String>,
    pub report: SessionReport,
    pub config: Config,
}
