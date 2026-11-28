use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

fn default_poll_s() -> u64 {
    5
}

fn default_timeout_s() -> u64 {
    90
}

fn default_duration_s() -> u64 {
    90 * 60
}

fn default_report_after_s() -> u64 {
    65 * 60
}

fn default_min_free_kb() -> u64 {
    8 * 1024
}

fn default_mqtt_host() -> String {
    "localhost".to_owned()
}

fn default_base_topic() -> String {
    "zigbee2mqtt".to_owned()
}

fn default_serial() -> String {
    "/dev/ttyUSB0".to_owned()
}

fn default_data_dir() -> PathBuf {
    PathBuf::from("/etc/zigbee2mqtt")
}

fn default_free_path() -> PathBuf {
    PathBuf::from("/")
}

fn default_node_service() -> String {
    "/etc/init.d/zigbee2mqtt".to_owned()
}

fn default_rust_service() -> String {
    "/etc/init.d/zigbee2mqtt-rs-hil".to_owned()
}

fn default_node_process() -> String {
    "/opt/zigbee2mqtt/index.js".to_owned()
}

fn default_rust_process() -> String {
    "/usr/bin/zigbee2mqtt-rs".to_owned()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub session_id: String,
    #[serde(default = "default_duration_s")]
    pub duration_s: u64,
    #[serde(default = "default_poll_s")]
    pub poll_s: u64,
    #[serde(default = "default_report_after_s")]
    pub report_after_s: u64,
    #[serde(default = "default_timeout_s")]
    pub service_timeout_s: u64,
    #[serde(default = "default_min_free_kb")]
    pub min_free_kb: u64,
    #[serde(default = "default_mqtt_host")]
    pub mqtt_host: String,
    #[serde(default = "default_base_topic")]
    pub base_topic: String,
    #[serde(default = "default_serial")]
    pub serial_port: String,
    #[serde(default = "default_data_dir")]
    pub data_dir: PathBuf,
    /// Node.js data directory whose configuration must survive the session.
    #[serde(default = "default_data_dir")]
    pub node_data_dir: PathBuf,
    /// Filesystem checked for free space (the overlay root, not /tmp).
    #[serde(default = "default_free_path")]
    pub free_path: PathBuf,
    pub backup_dir: PathBuf,
    pub report_dir: PathBuf,
    #[serde(default = "default_node_service")]
    pub node_service: String,
    #[serde(default = "default_rust_service")]
    pub rust_service: String,
    #[serde(default = "default_node_process")]
    pub node_process: String,
    #[serde(default = "default_rust_process")]
    pub rust_process: String,
    /// IEEE of the sleepy sensor that must produce the slow report.
    pub sensor_ieee: String,
    #[serde(default)]
    pub expected_pan_id: Option<u16>,
    #[serde(default)]
    pub expected_channel: Option<u8>,
    /// Optional NDJSON source with raw ZCL frames (`{"at":ms,"ieee":"..","bytes":"hex"}`).
    #[serde(default)]
    pub raw_source: Option<PathBuf>,
    /// Optional heartbeat owned by the orchestrator; stale heartbeats never
    /// abort a session because the runner is deliberately SSH-independent.
    #[serde(default)]
    pub orchestrator_heartbeat: Option<PathBuf>,
    /// Preflight-only mode used by the simulations: do not start services.
    #[serde(default)]
    pub simulate_services: bool,
}

impl Config {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("read config {}: {error}", path.display()))?;
        let config: Self = serde_json::from_str(&text)
            .map_err(|error| format!("parse config {}: {error}", path.display()))?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.duration_s == 0 || self.poll_s == 0 {
            return Err("duration_s and poll_s must be non-zero".to_owned());
        }
        if self.report_after_s > self.duration_s {
            return Err("report_after_s must not exceed duration_s".to_owned());
        }
        // The Rust data directory may live on tmpfs during an approved HIL
        // window, but backups, reports and the Node data directory must be
        // durable and never the only copy in /tmp.
        for (name, path) in [
            ("backup_dir", &self.backup_dir),
            ("report_dir", &self.report_dir),
            ("node_data_dir", &self.node_data_dir),
        ] {
            if path.as_os_str().is_empty() {
                return Err(format!("{name} is required"));
            }
            if is_tmp_path(path) {
                return Err(format!(
                    "{name} must not be under /tmp (found {})",
                    path.display()
                ));
            }
        }
        if self.sensor_ieee.trim().is_empty() {
            return Err("sensor_ieee is required".to_owned());
        }
        Ok(())
    }

    pub fn state_path(&self) -> PathBuf {
        self.report_dir.join("session-state.json")
    }

    pub fn report_json_path(&self) -> PathBuf {
        self.report_dir.join("report.json")
    }

    pub fn report_md_path(&self) -> PathBuf {
        self.report_dir.join("report.md")
    }

    pub fn raw_frames_path(&self) -> PathBuf {
        self.report_dir.join("raw-frames.ndjson")
    }
}

fn is_tmp_path(path: &Path) -> bool {
    let text = path.to_string_lossy();
    text == "/tmp" || text.starts_with("/tmp/")
}
