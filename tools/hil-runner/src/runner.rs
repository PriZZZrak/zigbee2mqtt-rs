use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use crate::config::Config;
use crate::env::{Clock, Environment, Event, Holder, ServiceAction};
use crate::model::{Latency, Phase, RollbackStatus, SessionReport, SessionState, Verdict};

const PORT_POLL_MS: u64 = 250;

pub struct Runner<'a, C: Clock, E: Environment> {
    config: Config,
    clock: &'a C,
    env: &'a mut E,
    report: SessionReport,
    baseline_hashes: BTreeMap<String, String>,
    baseline_pan_id: Option<u16>,
    baseline_channel: Option<u8>,
    baseline_coordinator: Option<String>,
    started_ms: u64,
    deadline_ms: u64,
    fatal: Option<String>,
    heartbeat_warned: bool,
    pending_raw: Vec<(u64, Option<String>)>,
    sensor_raw_pending: Vec<u64>,
    latencies: Vec<u64>,
    success_seen: bool,
    last_bridge_report_at: Option<u64>,
    pending_mqtt_since: Option<u64>,
    last_sensor_mqtt_at: Option<u64>,
    report_after_noted: bool,
    last_health_ms: u64,
    lock_path: std::path::PathBuf,
}

impl<'a, C: Clock, E: Environment> Runner<'a, C, E> {
    pub fn new(config: Config, clock: &'a C, env: &'a mut E) -> Self {
        let report = SessionReport::empty(&config);
        Self {
            config,
            clock,
            env,
            report,
            baseline_hashes: BTreeMap::new(),
            baseline_pan_id: None,
            baseline_channel: None,
            baseline_coordinator: None,
            started_ms: 0,
            deadline_ms: 0,
            fatal: None,
            heartbeat_warned: false,
            pending_raw: Vec::new(),
            sensor_raw_pending: Vec::new(),
            latencies: Vec::new(),
            success_seen: false,
            last_bridge_report_at: None,
            pending_mqtt_since: None,
            last_sensor_mqtt_at: None,
            report_after_noted: false,
            last_health_ms: 0,
            lock_path: std::path::PathBuf::new(),
        }
    }

    /// Full session: preflight, switch to Rust, bounded observation window,
    /// mandatory rollback to Node.js.
    pub fn run(mut self) -> SessionReport {
        if let Err(error) = self.acquire_lock() {
            self.fatal = Some(format!("session lock: {error}"));
            self.report.errors.push(format!("session lock: {error}"));
            self.finalize();
            return self.report;
        }
        if let Err(error) = self.preflight() {
            self.fatal = Some(format!("preflight: {error}"));
            self.report.errors.push(format!("preflight: {error}"));
            self.report
                .notes
                .push("preflight failed; no Rust service was started".to_owned());
            self.rollback();
            self.finalize();
            return self.report;
        }

        if let Err(error) = self.start_rust() {
            self.fatal = Some(error.clone());
            self.report.errors.push(error);
            self.rollback();
            self.finalize();
            return self.report;
        }

        self.report.started_at = iso8601(self.started_ms);
        self.observe();

        let fatal = self.fatal.clone();
        if let Some(fatal) = fatal {
            self.report.errors.push(fatal);
        }
        self.rollback();
        self.finalize();
        self.report
    }

    fn acquire_lock(&mut self) -> Result<(), String> {
        std::fs::create_dir_all(&self.config.report_dir)
            .map_err(|error| format!("create report dir: {error}"))?;
        self.lock_path = self.config.report_dir.join("session.lock");
        if let Ok(text) = std::fs::read_to_string(&self.lock_path) {
            if let Some(pid) = text
                .lines()
                .next()
                .and_then(|line| line.strip_prefix("pid="))
                .and_then(|value| value.parse::<u32>().ok())
                && Path::new(&format!("/proc/{pid}")).exists()
            {
                return Err(format!(
                    "another HIL session is active (pid {pid}, lock {})",
                    self.lock_path.display()
                ));
            }
            let _ = std::fs::remove_file(&self.lock_path);
        }
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&self.lock_path)
            .map_err(|error| format!("create {}: {error}", self.lock_path.display()))?;
        use std::io::Write;
        writeln!(file, "pid={}", std::process::id())
            .and_then(|_| writeln!(file, "session={}", self.config.session_id))
            .map_err(|error| format!("write lock: {error}"))?;
        Ok(())
    }

    fn release_lock(&mut self) {
        let _ = std::fs::remove_file(&self.lock_path);
        let _ = std::fs::remove_file(self.config.report_dir.join("STOP"));
    }

    fn stop_requested(&self) -> bool {
        self.config.report_dir.join("STOP").is_file()
    }

    fn check_publish_timeout(&mut self) {
        if self.sensor_raw_pending.is_empty() {
            return;
        }
        let timeout = self.config.publish_timeout_s.saturating_mul(1000);
        let now = self.clock.now_ms();
        if let Some(first) = self.sensor_raw_pending.first().copied()
            && now.saturating_sub(first) > timeout
        {
            self.fatal = Some(format!(
                "ZCL report for {} received at {} but no converter publish evidence within {} s (stage: fromZigbee)",
                self.config.sensor_ieee,
                iso8601(first),
                self.config.publish_timeout_s
            ));
        }
        if let Some(first) = self.pending_mqtt_since
            && !self.last_sensor_mqtt_at.is_some_and(|mqtt| mqtt >= first)
            && now.saturating_sub(first) > timeout
        {
            self.fatal = Some(format!(
                "converter publish evidence for {} at {} has no fresh MQTT publication within {} s (stage: state -> publish)",
                self.config.sensor_ieee,
                iso8601(first),
                self.config.publish_timeout_s
            ));
        }
    }

    fn log_health(&mut self) {
        let holders = self.env.port_holders().unwrap_or_default();
        let bridge = self.env.bridge().unwrap_or_default();
        let free_kb = self.env.free_kb().unwrap_or(0);
        let metrics = holders
            .iter()
            .map(|holder| {
                let (rss_kb, vm_kb) = process_metrics(holder.pid);
                let rss_kb = self.env.process_rss_kb(holder.pid).or(rss_kb);
                json!({
                    "pid": holder.pid,
                    "command": holder.command,
                    "rss_kb": rss_kb,
                    "vm_kb": vm_kb,
                    "alive": Path::new(&format!("/proc/{}", holder.pid)).exists(),
                })
            })
            .collect::<Vec<_>>();
        self.log_event(json!({
            "type": "health",
            "at": self.clock.now_ms(),
            "phase": "running",
            "free_kb": free_kb,
            "min_free_kb": self.config.min_free_kb,
            "bridge_state": bridge.state,
            "bridge_state_at": bridge.state_at_ms,
            "pan_id": bridge.pan_id,
            "channel": bridge.channel,
            "coordinator": bridge.coordinator_ieee,
            "processes": metrics,
            "evidence_dropped": 0,
        }));
    }

    fn log_event(&self, value: Value) {
        let path = self.config.report_dir.join("events.ndjson");
        append_log(&path, &value, self.config.max_log_bytes);
    }

    fn preflight(&mut self) -> Result<(), String> {
        self.config.validate()?;
        self.write_state(Phase::Preflight)?;

        if !self.config.backup_dir.is_dir() {
            return Err(format!(
                "backup directory does not exist: {}",
                self.config.backup_dir.display()
            ));
        }
        if !directory_has_file(&self.config.backup_dir) {
            return Err(format!(
                "backup directory is empty: {}",
                self.config.backup_dir.display()
            ));
        }
        verify_backup(&self.config)?;
        std::fs::create_dir_all(&self.config.report_dir)
            .map_err(|error| format!("create report dir: {error}"))?;

        let free_kb = self.env.free_kb()?;
        if free_kb < self.config.min_free_kb {
            return Err(format!(
                "free space {free_kb} KiB is below minimum {} KiB",
                self.config.min_free_kb
            ));
        }

        self.baseline_hashes = self.env.config_hashes()?;
        if self.baseline_hashes.is_empty() {
            return Err("configuration hashes are empty".to_owned());
        }
        if let Some(raw) = &self.config.raw_source {
            if raw.is_file() {
                self.report
                    .notes
                    .push(format!("raw frame source: {}", raw.display()));
            } else {
                self.report.notes.push(format!(
                    "raw frame source is not available yet: {}",
                    raw.display()
                ));
            }
        } else {
            self.report
                .notes
                .push("no raw ZCL source; incoming reports equal MQTT publications".to_owned());
        }

        let holders = self.env.port_holders()?;
        if holders
            .iter()
            .any(|holder| is_rust(&self.config, &holder.command))
        {
            return Err("a Rust process already holds the serial port".to_owned());
        }
        let node = holders
            .iter()
            .find(|holder| is_node(&self.config, &holder.command))
            .ok_or_else(|| "Node.js does not hold the serial port (not running?)".to_owned())?;
        self.report.notes.push(format!(
            "preflight port owner: pid {} {}",
            node.pid, node.command
        ));

        if let Some(sensor) = self.env.bridge()?.devices.iter().find(|device| {
            device
                .ieee_address
                .eq_ignore_ascii_case(&self.config.sensor_ieee)
        }) {
            self.report.notes.push(format!(
                "sensor {} model {}",
                sensor.ieee_address, sensor.model
            ));
        }

        self.state_snapshot(Phase::Preflight)?;
        Ok(())
    }

    fn start_rust(&mut self) -> Result<(), String> {
        self.write_state(Phase::StoppingNode)?;
        self.stop_service(ServiceAction::Stop, &self.config.node_service.clone())?;
        self.wait_port(
            |holders| holders.is_empty(),
            "Node.js did not release the serial port",
        )?;

        self.write_state(Phase::StartingRust)?;
        let rust_started = self.clock.now_ms();
        self.start_service(ServiceAction::Start, &self.config.rust_service.clone())?;

        let expected_pan = self.config.expected_pan_id;
        let expected_channel = self.config.expected_channel;
        let timeout_ms = self.config.service_timeout_s.saturating_mul(1000);
        let deadline = rust_started.saturating_add(timeout_ms);
        loop {
            let holders = self.env.port_holders()?;
            let only_rust = !holders.is_empty()
                && holders
                    .iter()
                    .all(|holder| is_rust(&self.config, &holder.command));
            let bridge = self.env.bridge()?;
            let online =
                bridge.state.as_deref() == Some("online") && bridge.state_at_ms >= rust_started;
            let network_ok = expected_pan.is_none_or(|pan| bridge.pan_id == Some(pan))
                && expected_channel.is_none_or(|channel| bridge.channel == Some(channel));
            let devices_ok = !bridge.devices.is_empty();
            if only_rust && online && network_ok && devices_ok {
                self.baseline_pan_id = bridge.pan_id;
                self.baseline_channel = bridge.channel;
                self.baseline_coordinator = bridge.coordinator_ieee.clone();
                self.report.devices = bridge.devices.clone();
                self.started_ms = self.clock.now_ms();
                self.deadline_ms = self
                    .started_ms
                    .saturating_add(self.config.duration_s * 1000);
                self.state_snapshot(Phase::Running)?;
                return Ok(());
            }
            if self.clock.now_ms() >= deadline {
                return Err(format!(
                    "Rust bridge did not become ready within {} s (holders={}, online={}, network_ok={}, devices={})",
                    self.config.service_timeout_s,
                    holders.len(),
                    online,
                    network_ok,
                    bridge.devices.len()
                ));
            }
            self.clock.sleep(Duration::from_millis(PORT_POLL_MS));
        }
    }

    fn observe(&mut self) {
        loop {
            if self.stop_requested() {
                self.fatal = Some("stop requested by the operator".to_owned());
                return;
            }
            if let Some(fatal) = self.check_health() {
                self.fatal = Some(fatal);
                return;
            }
            match self.env.drain_events() {
                Ok(events) => self.consume_events(events),
                Err(error) => {
                    self.fatal = Some(format!("MQTT capture failed: {error}"));
                    return;
                }
            }
            self.check_heartbeat();
            self.check_publish_timeout();
            if !self.report_after_noted
                && !self.success_seen
                && self.clock.now_ms()
                    >= self
                        .started_ms
                        .saturating_add(self.config.report_after_s * 1000)
            {
                self.report_after_noted = true;
                self.report.notes.push(format!(
                    "no target-sensor publication after {} s; the sleep window is still open and INCONCLUSIVE remains possible",
                    self.config.report_after_s
                ));
                self.log_event(json!({
                    "type": "intermediate_check",
                    "at": self.clock.now_ms(),
                    "sensor_publications": self.report.mqtt_publications_sensor,
                    "verdict": "not_failed",
                }));
            }
            if self.success_seen && self.config.finish_on_confirmed {
                self.report
                    .notes
                    .push("fresh sensor publication confirmed; finishing early".to_owned());
                return;
            }
            if self.clock.now_ms() >= self.deadline_ms {
                self.report.notes.push(format!(
                    "observation window ended after {} s",
                    self.config.duration_s
                ));
                return;
            }
            if self.clock.now_ms().saturating_sub(self.last_health_ms)
                >= self.config.health_s.saturating_mul(1000)
            {
                self.last_health_ms = self.clock.now_ms();
                self.log_health();
            }
            self.clock
                .sleep(Duration::from_millis(self.config.poll_s * 1000));
        }
    }

    fn check_health(&mut self) -> Option<String> {
        let holders = match self.env.port_holders() {
            Ok(holders) => holders,
            Err(error) => return Some(format!("port probe failed: {error}")),
        };
        if let Some(node) = holders
            .iter()
            .find(|holder| is_node(&self.config, &holder.command))
        {
            return Some(format!(
                "Node.js still holds the serial port during the Rust session (pid {})",
                node.pid
            ));
        }
        let rust = holders
            .iter()
            .filter(|holder| is_rust(&self.config, &holder.command))
            .count();
        if rust == 0 {
            return Some("Rust process is no longer holding the serial port".to_owned());
        }
        if rust > 1 {
            return Some(format!("{rust} Rust processes hold the serial port"));
        }

        let bridge = match self.env.bridge() {
            Ok(bridge) => bridge,
            Err(error) => return Some(format!("bridge probe failed: {error}")),
        };
        if bridge.state.as_deref() == Some("offline") && bridge.state_at_ms >= self.started_ms {
            return Some("bridge/state reported offline".to_owned());
        }
        if bridge.state.as_deref() != Some("online") {
            return Some("bridge/state is not online".to_owned());
        }
        if let Some(pan) = self.baseline_pan_id
            && bridge.pan_id != Some(pan)
        {
            return Some(format!(
                "PAN ID changed or missing: expected {pan}, got {:?}",
                bridge.pan_id
            ));
        }
        if let Some(channel) = self.baseline_channel
            && bridge.channel != Some(channel)
        {
            return Some(format!(
                "channel changed or missing: expected {channel}, got {:?}",
                bridge.channel
            ));
        }
        if let Some(expected) = self.baseline_coordinator.as_deref() {
            match bridge.coordinator_ieee.as_deref() {
                Some(actual) if expected.eq_ignore_ascii_case(actual) => {}
                Some(actual) => {
                    return Some(format!(
                        "coordinator changed: expected {expected}, got {actual}"
                    ));
                }
                None => return Some("coordinator information is missing".to_owned()),
            }
        }
        if !bridge.devices.is_empty() {
            self.report.devices = bridge.devices;
        }

        for holder in &holders {
            if let Some(rss) = self.env.process_rss_kb(holder.pid)
                && rss > self.config.max_rss_kb
            {
                return Some(format!(
                    "process {} exceeded the RSS limit: {} KiB > {} KiB",
                    holder.pid, rss, self.config.max_rss_kb
                ));
            }
        }

        match self.env.free_kb() {
            Ok(free) if free >= self.config.min_free_kb => {}
            Ok(free) => {
                return Some(format!(
                    "free space {free} KiB fell below minimum {} KiB",
                    self.config.min_free_kb
                ));
            }
            Err(error) => return Some(format!("disk probe failed: {error}")),
        }
        None
    }

    fn consume_events(&mut self, events: Vec<Event>) {
        for event in events {
            match event {
                Event::EvidencePublish {
                    at_ms,
                    ieee,
                    payload,
                } => {
                    let sensor = ieee.eq_ignore_ascii_case(&self.config.sensor_ieee);
                    let has_report = payload.get("temperature").and_then(Value::as_f64).is_some()
                        || payload.get("humidity").and_then(Value::as_f64).is_some();
                    self.log_event(json!({
                        "type": "bridge_publish",
                        "at": at_ms,
                        "ieee": ieee,
                        "target": sensor,
                        "has_report": has_report,
                        "payload": payload,
                    }));
                    if sensor && has_report && at_ms >= self.started_ms {
                        self.report.bridge_publishes_sensor += 1;
                        self.last_bridge_report_at = Some(at_ms);
                        if !self.last_sensor_mqtt_at.is_some_and(|mqtt| mqtt >= at_ms) {
                            self.pending_mqtt_since = Some(at_ms);
                        }
                        if !self.sensor_raw_pending.is_empty() {
                            self.sensor_raw_pending.remove(0);
                            self.report.decoded_events += 1;
                        }
                    }
                }
                Event::Raw {
                    at_ms,
                    ieee,
                    endpoint,
                    cluster,
                    message_type,
                    tsn,
                    manufacturer_code,
                    bytes,
                    data,
                } => {
                    self.report.raw_rx_total += 1;
                    self.report.raw_frames += 1;
                    let sensor = ieee
                        .as_deref()
                        .is_some_and(|ieee| ieee.eq_ignore_ascii_case(&self.config.sensor_ieee));
                    let measurement = data.as_ref().is_some_and(is_sensor_measurement);
                    if sensor && measurement {
                        self.report.raw_rx_sensor += 1;
                        self.sensor_raw_pending.push(at_ms);
                    }
                    self.pending_raw.push((at_ms, ieee.clone()));
                    while self.pending_raw.len() > 4096 {
                        self.pending_raw.remove(0);
                        self.report.internal_drops += 1;
                    }
                    while self.sensor_raw_pending.len() > 512 {
                        self.sensor_raw_pending.remove(0);
                        self.report.internal_drops += 1;
                    }
                    self.log_event(json!({
                        "type": "frame",
                        "at": at_ms,
                        "ieee": ieee,
                        "endpoint": endpoint,
                        "cluster": cluster,
                        "messageType": message_type,
                        "tsn": tsn,
                        "manufacturerCode": manufacturer_code,
                        "bytes": bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
                        "target": sensor,
                        "measurement": measurement,
                    }));
                    if let Err(error) = self.save_raw(at_ms, bytes) {
                        self.report
                            .errors
                            .push(format!("raw frame capture: {error}"));
                    }
                }
                Event::Publication {
                    at_ms,
                    ieee,
                    payload,
                    retained,
                } => {
                    if retained {
                        self.report.retained_ignored += 1;
                        self.log_event(json!({
                            "type": "retained_ignored",
                            "at": at_ms,
                            "ieee": ieee,
                            "payload": payload,
                        }));
                        continue;
                    }
                    let fresh = at_ms >= self.started_ms;
                    if !fresh {
                        self.report.retained_ignored += 1;
                        self.log_event(json!({
                            "type": "stale_ignored",
                            "at": at_ms,
                            "ieee": ieee,
                            "payload": payload,
                        }));
                        continue;
                    }
                    let sensor = ieee.eq_ignore_ascii_case(&self.config.sensor_ieee);
                    self.report.mqtt_publications_total += 1;
                    let has_report = payload.get("temperature").and_then(Value::as_f64).is_some()
                        || payload.get("humidity").and_then(Value::as_f64).is_some();
                    let bridge_backed = self
                        .last_bridge_report_at
                        .is_some_and(|bridge_at| at_ms >= bridge_at && at_ms - bridge_at <= 5_000);
                    if sensor && has_report && !bridge_backed {
                        self.report.cached_publications_ignored += 1;
                        self.log_event(json!({
                            "type": "cached_publication_ignored",
                            "at": at_ms,
                            "ieee": ieee,
                            "payload": payload,
                        }));
                        continue;
                    }
                    if sensor && has_report {
                        self.report.mqtt_publications_sensor += 1;
                        self.last_sensor_mqtt_at = Some(at_ms);
                        self.pending_mqtt_since = None;
                    }
                    if sensor && has_report {
                        if self.report.first_temperature_at.is_none()
                            && payload.get("temperature").and_then(Value::as_f64).is_some()
                        {
                            self.report.first_temperature_at = Some(iso8601(at_ms));
                        }
                        if self.report.first_humidity_at.is_none()
                            && payload.get("humidity").and_then(Value::as_f64).is_some()
                        {
                            self.report.first_humidity_at = Some(iso8601(at_ms));
                        }
                    }

                    let latency = self.match_latency(&ieee, at_ms);
                    if let Some(latency) = latency {
                        self.latencies.push(latency);
                        while self.latencies.len() > 4096 {
                            self.latencies.remove(0);
                            self.report.internal_drops += 1;
                        }
                    }
                    let confirmed = sensor
                        && has_report
                        && bridge_backed
                        && (self.config.raw_source.is_none() || self.report.decoded_events > 0);
                    if confirmed {
                        self.success_seen = true;
                    }
                    self.log_event(json!({
                        "type": "publication",
                        "at": at_ms,
                        "ieee": ieee,
                        "target": sensor,
                        "fresh": true,
                        "confirmed": confirmed,
                        "payload": payload,
                    }));
                }
            }
        }
    }

    fn match_latency(&mut self, ieee: &str, published_at: u64) -> Option<u64> {
        // Verification requires a proven IEEE. An unknown raw frame must
        // never be attached to a publication just because it arrived nearby.
        let position = self.pending_raw.iter().position(|(at, raw_ieee)| {
            *at <= published_at
                && published_at.saturating_sub(*at) <= 60_000
                && raw_ieee
                    .as_deref()
                    .is_some_and(|raw_ieee| raw_ieee.eq_ignore_ascii_case(ieee))
        })?;
        let (raw_at, _) = self.pending_raw.remove(position);
        Some(published_at.saturating_sub(raw_at))
    }

    fn check_heartbeat(&mut self) {
        let Some(path) = &self.config.orchestrator_heartbeat else {
            return;
        };
        let stale = match std::fs::metadata(path).and_then(|metadata| metadata.modified()) {
            Ok(modified) => modified
                .elapsed()
                .map(|age| age.as_secs() > self.config.poll_s.saturating_mul(3))
                .unwrap_or(true),
            Err(_) => true,
        };
        if stale && !self.heartbeat_warned {
            self.heartbeat_warned = true;
            self.report.notes.push(
                "orchestrator heartbeat is stale; the session deadline remains authoritative"
                    .to_owned(),
            );
        }
    }

    fn rollback(&mut self) {
        let _ = self.write_state(Phase::RollingBack);
        let mut status = RollbackStatus {
            attempted: true,
            ..Default::default()
        };

        let node_was_running = self
            .env
            .port_holders()
            .unwrap_or_default()
            .iter()
            .any(|holder| is_node(&self.config, &holder.command));

        if let Err(error) =
            self.stop_service(ServiceAction::Stop, &self.config.rust_service.clone())
        {
            status.errors.push(format!("stop Rust: {error}"));
        }
        let rust_process = self.config.rust_process.clone();
        if let Err(error) = self.wait_port(
            |holders| {
                !holders
                    .iter()
                    .any(|holder| holder.command.contains(&rust_process))
            },
            "Rust did not release the serial port",
        ) {
            status.errors.push(error);
        }

        if !node_was_running {
            if let Err(error) = self.wait_port(|holders| holders.is_empty(), "serial port is busy")
            {
                status.errors.push(error);
            }
            if let Err(error) =
                self.start_service(ServiceAction::Start, &self.config.node_service.clone())
            {
                status.errors.push(format!("start Node: {error}"));
            }
        }

        let node_started = self.clock.now_ms();
        let timeout_ms = self.config.service_timeout_s.saturating_mul(1000);
        let deadline = node_started.saturating_add(timeout_ms);
        loop {
            let holders = self.env.port_holders().unwrap_or_default();
            let node = holders
                .iter()
                .find(|holder| is_node(&self.config, &holder.command))
                .cloned();
            let rust = holders
                .iter()
                .any(|holder| is_rust(&self.config, &holder.command));
            let bridge = self.env.bridge().unwrap_or_default();
            let online = bridge.state.as_deref() == Some("online")
                && (node_was_running || bridge.state_at_ms >= node_started);
            let coordinator = bridge.coordinator_ieee.clone();
            if let Some(node) = node.clone()
                && !rust
                && online
                && coordinator.is_some()
            {
                status.node_online = true;
                status.coordinator_ok = true;
                status.port_owner = Some(format!("{} {}", node.pid, node.command));
                break;
            }
            if self.clock.now_ms() >= deadline {
                status.node_online = node.is_some() && !rust;
                status.coordinator_ok = coordinator.is_some();
                status.port_owner = node.map(|node| format!("{} {}", node.pid, node.command));
                status.errors.push(format!(
                    "Node.js did not become online and coordinator-ready within {} s",
                    self.config.service_timeout_s
                ));
                break;
            }
            self.clock.sleep(Duration::from_millis(PORT_POLL_MS));
        }

        match self.env.config_hashes() {
            Ok(hashes) => match stable_hashes_equal(&self.baseline_hashes, &hashes) {
                Some(true) => status.config_unchanged = true,
                Some(false) => {
                    status.errors.push(
                        "configuration/database hashes changed during the session".to_owned(),
                    );
                }
                None => {
                    status
                        .errors
                        .push("configuration baseline is incomplete".to_owned());
                }
            },
            Err(error) => status
                .errors
                .push(format!("configuration hash probe failed: {error}")),
        }

        status.ok = status.node_online && status.coordinator_ok && status.config_unchanged;
        self.report.rollback = status;
        let _ = self.write_report();
        let _ = self.write_state(Phase::Done);
    }

    fn finalize(&mut self) {
        if !self.sensor_raw_pending.is_empty() && self.config.raw_source.is_some() {
            let message = format!(
                "ZCL report for {} was received but no converter publish evidence was observed (stage: fromZigbee)",
                self.config.sensor_ieee
            );
            self.report.errors.push(message.clone());
            self.fatal.get_or_insert(message);
        }
        if let Some(at) = self.pending_mqtt_since
            && !self.last_sensor_mqtt_at.is_some_and(|mqtt| mqtt >= at)
        {
            let message = format!(
                "converter publish evidence for {} at {} was not followed by MQTT publication (stage: state -> publish)",
                self.config.sensor_ieee,
                iso8601(at)
            );
            self.report.errors.push(message.clone());
            self.fatal.get_or_insert(message);
        }
        self.release_lock();
        self.report.ended_at = Some(iso8601(self.clock.now_ms()));
        if self.started_ms > 0 {
            self.report.duration_s = self.clock.now_ms().saturating_sub(self.started_ms) / 1000;
        }

        self.report.internal_drops = self
            .report
            .internal_drops
            .saturating_add(self.env.dropped_events());
        if self.report.internal_drops > 0 {
            let message = format!(
                "internal event queue dropped {} event(s); evidence is incomplete",
                self.report.internal_drops
            );
            self.report.errors.push(message.clone());
            self.fatal.get_or_insert(message);
        }
        if self.config.raw_source.is_some() {
            self.report.losses = Some(
                self.report
                    .raw_rx_sensor
                    .saturating_sub(self.report.decoded_events),
            );
            self.report.data_quality =
                if self.report.raw_rx_sensor > 0 || self.report.mqtt_publications_sensor > 0 {
                    crate::model::DataQuality::Full
                } else {
                    crate::model::DataQuality::Insufficient
                };
        } else {
            // MQTT is not a substitute for raw Zigbee evidence: losses remain
            // unknown and the best possible verdict is LIMITED.
            self.report.losses = None;
            self.report.data_quality = if self.report.mqtt_publications_sensor > 0 {
                crate::model::DataQuality::MqttOnly
            } else {
                crate::model::DataQuality::Insufficient
            };
        }

        if !self.latencies.is_empty() {
            self.latencies.sort_unstable();
            let median = self.latencies[self.latencies.len() / 2];
            self.report.latency_ms = Some(Latency {
                samples: self.latencies.len() as u64,
                min_ms: self.latencies[0],
                median_ms: median,
                max_ms: *self.latencies.last().unwrap_or(&median),
            });
        }

        let rollback_ok = self.report.rollback.ok;
        self.report
            .errors
            .extend(self.report.rollback.errors.clone());
        self.report.verdict = if self.fatal.is_some() || !rollback_ok {
            Verdict::Fail
        } else if self.config.raw_source.is_some() {
            if self.report.raw_rx_sensor == 0 {
                self.report.notes.push(
                    "no ZCL report from the target sensor inside the window; the sleepy sensor was not polled"
                        .to_owned(),
                );
                Verdict::Inconclusive
            } else if self.report.decoded_events == 0 || self.report.losses.unwrap_or(0) > 0 {
                Verdict::Fail
            } else {
                Verdict::Pass
            }
        } else if self.report.mqtt_publications_sensor > 0 {
            self.report.notes.push(
                "MQTT-only evidence: RX->decode losses are unknown; verdict is LIMITED".to_owned(),
            );
            Verdict::Limited
        } else {
            self.report
                .notes
                .push("no fresh publication from the target sensor inside the window".to_owned());
            Verdict::Inconclusive
        };

        if self.report.started_at.is_empty() {
            self.report.started_at = iso8601(self.clock.now_ms());
        }
        let _ = self.write_report();
        let _ = self.write_state(Phase::Done);
    }

    fn wait_port<F>(&mut self, predicate: F, message: &str) -> Result<(), String>
    where
        F: Fn(&[Holder]) -> bool,
    {
        let deadline = self
            .clock
            .now_ms()
            .saturating_add(self.config.service_timeout_s * 1000);
        loop {
            let holders = self.env.port_holders()?;
            if predicate(&holders) {
                return Ok(());
            }
            if self.clock.now_ms() >= deadline {
                let owners = holders
                    .iter()
                    .map(|holder| format!("{} {}", holder.pid, holder.command))
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(format!(
                    "{message} within {} s ({owners})",
                    self.config.service_timeout_s
                ));
            }
            self.clock.sleep(Duration::from_millis(PORT_POLL_MS));
        }
    }

    fn stop_service(&mut self, action: ServiceAction, service: &str) -> Result<(), String> {
        self.env.service(action, service)
    }

    fn start_service(&mut self, action: ServiceAction, service: &str) -> Result<(), String> {
        self.env.service(action, service)
    }

    fn save_raw(&mut self, at_ms: u64, bytes: Vec<u8>) -> Result<(), String> {
        use std::io::Write;
        let path = self.config.raw_frames_path();
        let size = std::fs::metadata(&path)
            .map(|metadata| metadata.len())
            .unwrap_or(0);
        if size >= self.config.max_raw_bytes {
            let rotated = path.with_extension("ndjson.1");
            let _ = std::fs::rename(&path, rotated);
        }
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|error| error.to_string())?;
        let hex = bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        writeln!(file, "{{\"at\":{at_ms},\"bytes\":\"{hex}\"}}").map_err(|error| error.to_string())
    }

    fn state_snapshot(&mut self, phase: Phase) -> Result<(), String> {
        self.write_state(phase)
    }

    fn write_state(&mut self, phase: Phase) -> Result<(), String> {
        let state = SessionState {
            session_id: self.config.session_id.clone(),
            phase,
            started_ms: self.started_ms,
            deadline_ms: self.deadline_ms,
            baseline_hashes: self.baseline_hashes.clone(),
            report: self.report.clone(),
            config: self.config.clone(),
        };
        write_json_atomic(&self.config.state_path(), &state)
    }

    fn write_report(&self) -> Result<(), String> {
        let json = serde_json::to_string_pretty(&self.report)
            .map_err(|error| format!("serialize report: {error}"))?;
        std::fs::write(self.config.report_json_path(), json)
            .map_err(|error| format!("write report.json: {error}"))?;
        let md = render_markdown(&self.report);
        std::fs::write(self.config.report_md_path(), md)
            .map_err(|error| format!("write report.md: {error}"))
    }
}

/// Roll back after an interrupted session (SSH loss, host reboot, watchdog).
/// State is read from `config.report_dir/session-state.json`.
pub fn recover<C: Clock, E: Environment>(
    config: &Config,
    clock: &C,
    env: &mut E,
) -> Result<SessionReport, String> {
    let path = config.state_path();
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("read state {}: {error}", path.display()))?;
    let mut state: SessionState = serde_json::from_str(&text)
        .map_err(|error| format!("parse state {}: {error}", path.display()))?;
    if state.phase == Phase::Done {
        return Ok(state.report);
    }

    let mut runner = Runner::new(config.clone(), clock, env);
    runner.baseline_hashes = state.baseline_hashes.clone();
    runner.report = state.report.clone();
    runner.started_ms = state.started_ms;
    runner.deadline_ms = state.deadline_ms;
    runner.report.errors.push(format!(
        "session recovered from phase {:?} (SSH loss or host reboot)",
        state.phase
    ));
    runner.fatal = Some("session interrupted before completion".to_owned());
    runner.rollback();

    runner.report.ended_at = Some(iso8601(clock.now_ms()));
    runner.report.verdict = Verdict::Fail;
    runner.report.notes.push(
        "recovery mode always restores Node.js; the interrupted Rust window is not a PASS"
            .to_owned(),
    );
    runner
        .report
        .errors
        .extend(runner.report.rollback.errors.clone());
    if runner.report.started_at.is_empty() {
        runner.report.started_at = iso8601(clock.now_ms());
    }
    runner.write_report()?;
    state.phase = Phase::Done;
    state.report = runner.report.clone();
    write_json_atomic(&path, &state)?;
    Ok(runner.report)
}

/// Create a new confirmed backup copy under `backup_root`. The function never
/// overwrites or deletes an existing copy; a partial failed copy is left for
/// inspection and is not marked CONFIRMED.
pub fn create_backup(config: &Config, stamp: u64) -> Result<std::path::PathBuf, String> {
    let root = config
        .backup_root
        .as_ref()
        .ok_or_else(|| "backup_root is not configured".to_owned())?;
    std::fs::create_dir_all(root).map_err(|error| format!("create backup root: {error}"))?;
    let dest = root.join(format!("node-{stamp}"));
    if dest.exists() {
        return Err(format!(
            "backup destination already exists: {}",
            dest.display()
        ));
    }
    let source_bytes = directory_size(&config.node_data_dir)?;
    let free_kb = df_free_kb(root)?;
    let needed_kb = source_bytes / 1024 + config.min_free_kb;
    if free_kb < needed_kb {
        return Err(format!(
            "not enough space for backup: free {free_kb} KiB, need {needed_kb} KiB"
        ));
    }
    std::fs::create_dir(&dest).map_err(|error| format!("create {}: {error}", dest.display()))?;
    let archive = dest.join("node-data.tar.gz");
    let status = std::process::Command::new("tar")
        .arg("-czf")
        .arg(&archive)
        .arg("-C")
        .arg(&config.node_data_dir)
        .arg(".")
        .status()
        .map_err(|error| format!("tar: {error}"))?;
    if !status.success() {
        return Err(format!("tar failed with {status}"));
    }
    let output = std::process::Command::new("sha256sum")
        .arg("node-data.tar.gz")
        .current_dir(&dest)
        .output()
        .map_err(|error| format!("sha256sum: {error}"))?;
    if !output.status.success() {
        return Err("sha256sum failed".to_owned());
    }
    std::fs::write(dest.join("SHA256SUMS"), output.stdout)
        .map_err(|error| format!("write SHA256SUMS: {error}"))?;
    verify_backup_dir(&dest)?;
    std::fs::write(dest.join("CONFIRMED"), b"copy verified\n")
        .map_err(|error| format!("write CONFIRMED: {error}"))?;
    Ok(dest)
}

fn verify_backup(config: &Config) -> Result<(), String> {
    let dir = &config.backup_dir;
    let sums = config
        .backup_checksums
        .clone()
        .unwrap_or_else(|| dir.join("SHA256SUMS"));
    if !sums.is_file() {
        if config.require_backup_checksums {
            return Err(format!(
                "backup checksum manifest is missing: {}",
                sums.display()
            ));
        }
        return Ok(());
    }
    verify_checksums(dir, &sums)?;
    if config.require_backup_confirmed && !dir.join("CONFIRMED").is_file() {
        return Err(format!(
            "backup is not marked CONFIRMED: {}",
            dir.join("CONFIRMED").display()
        ));
    }
    Ok(())
}

fn verify_backup_dir(dir: &Path) -> Result<(), String> {
    verify_checksums(dir, &dir.join("SHA256SUMS"))
}

fn verify_checksums(dir: &Path, sums: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(sums)
        .map_err(|error| format!("read {}: {error}", sums.display()))?;
    let base = sums.parent().unwrap_or(dir);
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let expected = parts
            .next()
            .ok_or_else(|| format!("bad checksum line {}", index + 1))?;
        let name = parts
            .next()
            .ok_or_else(|| format!("bad checksum line {}", index + 1))?
            .trim_start_matches('*');
        let path = if Path::new(name).is_absolute() {
            Path::new(name).to_path_buf()
        } else {
            base.join(name)
        };
        let output = std::process::Command::new("sha256sum")
            .arg(&path)
            .output()
            .map_err(|error| format!("sha256sum {}: {error}", path.display()))?;
        if !output.status.success() {
            return Err(format!("checksum target is unreadable: {}", path.display()));
        }
        let actual = String::from_utf8_lossy(&output.stdout)
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_owned();
        if actual != expected {
            return Err(format!(
                "checksum mismatch for {}: expected {expected}, got {actual}",
                path.display()
            ));
        }
    }
    Ok(())
}

fn directory_size(path: &Path) -> Result<u64, String> {
    let mut total = 0u64;
    let entries =
        std::fs::read_dir(path).map_err(|error| format!("read {}: {error}", path.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            total = total.saturating_add(directory_size(&path)?);
        } else if let Ok(metadata) = path.metadata() {
            total = total.saturating_add(metadata.len());
        }
    }
    Ok(total)
}

fn df_free_kb(path: &Path) -> Result<u64, String> {
    let output = std::process::Command::new("df")
        .arg("-k")
        .arg(path)
        .output()
        .map_err(|error| format!("df: {error}"))?;
    if !output.status.success() {
        return Err("df failed".to_owned());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().last().unwrap_or_default();
    line.split_whitespace()
        .nth(3)
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| format!("unexpected df output: {line}"))
}

/// Snapshot the evidence files without deleting or moving the originals.
pub fn collect_evidence(config: &Config, stamp: u64) -> Result<std::path::PathBuf, String> {
    let dest = config.report_dir.join(format!("collect-{stamp}"));
    if dest.exists() {
        return Err(format!("collection destination exists: {}", dest.display()));
    }
    std::fs::create_dir_all(&dest)
        .map_err(|error| format!("create {}: {error}", dest.display()))?;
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
            std::fs::copy(&source, &target)
                .map_err(|error| format!("copy {}: {error}", source.display()))?;
            copied.push(target);
        }
    }
    let summary = serde_json::json!({
        "session_id": config.session_id,
        "collected_at": stamp,
        "files": copied,
    });
    std::fs::write(
        dest.join("collect.json"),
        serde_json::to_string_pretty(&summary).unwrap_or_default(),
    )
    .map_err(|error| format!("write collect.json: {error}"))?;
    Ok(dest)
}

fn write_json_atomic<T: serde::Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let json = serde_json::to_string_pretty(value)
        .map_err(|error| format!("serialize {}: {error}", path.display()))?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, json)
        .map_err(|error| format!("write {}: {error}", temporary.display()))?;
    std::fs::rename(&temporary, path)
        .map_err(|error| format!("rename {}: {error}", temporary.display()))
}

fn render_markdown(report: &SessionReport) -> String {
    let latency = report
        .latency_ms
        .as_ref()
        .map(|latency| {
            format!(
                "{} samples, min {} ms, median {} ms, max {} ms",
                latency.samples, latency.min_ms, latency.median_ms, latency.max_ms
            )
        })
        .unwrap_or_else(|| "n/a (no raw frame source)".to_owned());
    let mut markdown = String::new();
    markdown.push_str("# HIL session report\n\n");
    markdown.push_str(&format!("- session: `{}`\n", report.session_id));
    markdown.push_str(&format!("- started: `{}`\n", report.started_at));
    markdown.push_str(&format!(
        "- ended: `{}`\n",
        report.ended_at.as_deref().unwrap_or("n/a")
    ));
    markdown.push_str(&format!("- actual duration: {} s\n", report.duration_s));
    markdown.push_str(&format!(
        "- configured window: {} s\n",
        report.configured_duration_s
    ));
    markdown.push_str(&format!("- verdict: **{:?}**\n\n", report.verdict));
    markdown.push_str("## Devices\n\n| IEEE | model | definition |\n|---|---|---|\n");
    for device in &report.devices {
        markdown.push_str(&format!(
            "| {} | {} | {} |\n",
            device.ieee_address,
            device.model,
            device.definition.as_deref().unwrap_or("-")
        ));
    }
    markdown.push_str("\n## Counters\n\n");
    markdown.push_str(&format!("- raw RX total: {}\n", report.raw_rx_total));
    markdown.push_str(&format!(
        "- raw RX target sensor: {}\n",
        report.raw_rx_sensor
    ));
    markdown.push_str(&format!(
        "- decoded target events: {}\n",
        report.decoded_events
    ));
    markdown.push_str(&format!(
        "- MQTT publications total: {}\n",
        report.mqtt_publications_total
    ));
    markdown.push_str(&format!(
        "- MQTT publications target sensor: {}\n",
        report.mqtt_publications_sensor
    ));
    markdown.push_str(&format!(
        "- retained ignored: {}\n",
        report.retained_ignored
    ));
    markdown.push_str(&format!(
        "- losses: {}\n",
        report
            .losses
            .map(|losses| losses.to_string())
            .unwrap_or_else(|| "unknown (no raw capture)".to_owned())
    ));
    markdown.push_str(&format!("- data quality: {:?}\n", report.data_quality));
    markdown.push_str(&format!("- raw frames archived: {}\n", report.raw_frames));
    markdown.push_str(&format!(
        "- first temperature: {}\n",
        report.first_temperature_at.as_deref().unwrap_or("n/a")
    ));
    markdown.push_str(&format!(
        "- first humidity: {}\n",
        report.first_humidity_at.as_deref().unwrap_or("n/a")
    ));
    markdown.push_str(&format!("- latency RX -> MQTT: {latency}\n\n"));
    markdown.push_str("## Rollback\n\n");
    markdown.push_str(&format!("- attempted: {}\n", report.rollback.attempted));
    markdown.push_str(&format!("- Node online: {}\n", report.rollback.node_online));
    markdown.push_str(&format!(
        "- coordinator OK: {}\n",
        report.rollback.coordinator_ok
    ));
    markdown.push_str(&format!(
        "- configuration unchanged: {}\n",
        report.rollback.config_unchanged
    ));
    markdown.push_str(&format!(
        "- port owner: {}\n",
        report.rollback.port_owner.as_deref().unwrap_or("n/a")
    ));
    markdown.push_str(&format!("- rollback OK: {}\n\n", report.rollback.ok));
    if !report.errors.is_empty() {
        markdown.push_str("## Errors\n\n");
        for error in &report.errors {
            markdown.push_str(&format!("- {error}\n"));
        }
        markdown.push('\n');
    }
    if !report.notes.is_empty() {
        markdown.push_str("## Notes\n\n");
        for note in &report.notes {
            markdown.push_str(&format!("- {note}\n"));
        }
    }
    markdown
}

fn directory_has_file(path: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(path) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            return true;
        }
        if path.is_dir() && directory_has_file(&path) {
            return true;
        }
    }
    false
}

pub fn is_node(config: &Config, command: &str) -> bool {
    command.contains(&config.node_process)
        || (command.contains("node") && command.contains("zigbee2mqtt"))
}

pub fn is_rust(config: &Config, command: &str) -> bool {
    command.contains(&config.rust_process)
}

/// Convert epoch milliseconds to an ISO-8601 UTC timestamp without extra
/// crates (Howard Hinnant's civil-from-days algorithm).
pub fn iso8601(ms: u64) -> String {
    let seconds = (ms / 1000) as i64;
    let days = seconds.div_euclid(86_400);
    let rem = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60,
        ms % 1000
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    if month <= 2 {
        year += 1;
    }
    (year, month, day)
}

/// Only `configuration.yaml` is an invariant. `database.db`, `state.json` and
/// `coordinator_backup.json` are rewritten by normal Node.js runtime/shutdown
/// activity (e.g. `lastSeen`), so they are evidence, not rollback failures.
fn stable_hashes_equal(
    baseline: &BTreeMap<String, String>,
    current: &BTreeMap<String, String>,
) -> Option<bool> {
    match (
        baseline.get("configuration.yaml"),
        current.get("configuration.yaml"),
    ) {
        (Some(left), Some(right)) => Some(left == right),
        _ => None,
    }
}

fn process_metrics(pid: u32) -> (Option<u64>, Option<u64>) {
    let Ok(status) = std::fs::read_to_string(format!("/proc/{pid}/status")) else {
        return (None, None);
    };
    let mut rss = None;
    let mut vm = None;
    for line in status.lines() {
        if let Some(value) = line.strip_prefix("VmRSS:") {
            rss = value.split_whitespace().next().and_then(|v| v.parse().ok());
        } else if let Some(value) = line.strip_prefix("VmSize:") {
            vm = value.split_whitespace().next().and_then(|v| v.parse().ok());
        }
    }
    (rss, vm)
}

fn append_log(path: &Path, value: &Value, max_bytes: u64) {
    use std::io::Write;
    let line = match serde_json::to_string(value) {
        Ok(line) => line,
        Err(_) => return,
    };
    let size = std::fs::metadata(path)
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    if size.saturating_add(line.len() as u64 + 1) > max_bytes {
        let rotated = path.with_extension("ndjson.1");
        let _ = std::fs::rename(path, rotated);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{line}");
    }
}

fn is_sensor_measurement(data: &Value) -> bool {
    data.get("dpValues")
        .and_then(Value::as_array)
        .is_some_and(|values| {
            values
                .iter()
                .any(|value| matches!(value.get("dp").and_then(Value::as_u64), Some(1) | Some(2)))
        })
}
