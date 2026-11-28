use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::Config;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "UPPERCASE")]
pub enum Verdict {
    Pass,
    Fail,
    Inconclusive,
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
    pub incoming_reports: u64,
    pub decoded_reports: u64,
    pub fresh_publications: u64,
    pub losses: u64,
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
            incoming_reports: 0,
            decoded_reports: 0,
            fresh_publications: 0,
            losses: 0,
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
