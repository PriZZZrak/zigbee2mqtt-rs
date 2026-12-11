// Original: .upstream/zigbee2mqtt/index.js (entrypoint)
// Upstream revision: zigbee2mqtt 2.14.3 (3c841fdf).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use z2m_rs::controller::Controller;
use z2m_rs::event_bus::EventBus;
use z2m_rs::extension::frontend::windfront_assets_dir;
use z2m_rs::mqtt::Mqtt;
use z2m_rs::state::State;
use z2m_rs::util::logger::Logger;
use z2m_rs::util::onboarding;
use z2m_rs::util::settings::Settings;
use z2m_rs::util::{data, yaml};
use z2m_rs::zigbee::Zigbee;

/// Upstream `settings.read()`: an unreadable/invalid configuration is fatal.
fn read_settings(data_path: &std::path::Path) -> Settings {
    match Settings::read_data_dir(data_path) {
        Ok(settings) => settings,
        Err(error) => {
            eprintln!("Failed to read configuration.yaml: {error}");
            std::process::exit(1);
        }
    }
}

/// Idle threshold before the serial watchdog probes the coordinator with a
/// read-only `ZDO extNwkInfo` request. `Z2M_SERIAL_WATCHDOG_SECS=0` disables it.
fn serial_watchdog_idle_secs() -> u64 {
    std::env::var("Z2M_SERIAL_WATCHDOG_SECS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(600)
}

fn serial_watchdog_due(now_ms: u64, last_rx_ms: u64, idle_secs: u64) -> bool {
    idle_secs > 0
        && (last_rx_ms == 0 || now_ms.saturating_sub(last_rx_ms) >= idle_secs.saturating_mul(1000))
}

fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

/// Recover from a USB-serial stall where the process is alive and MQTT is
/// connected but no controller events arrive. A successful coordinator probe
/// proves the link is healthy; three consecutive failed probes trigger the
/// exit with a non-zero code, and procd respawns the process with a fresh
/// serial open. It never sends permit-join, network or NV commands.
fn spawn_serial_watchdog(zigbee: Arc<Zigbee>) {
    let idle_secs = serial_watchdog_idle_secs();
    if idle_secs == 0 {
        return;
    }
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(60));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ticker.tick().await;
        let mut failures = 0u32;
        loop {
            ticker.tick().await;
            if zigbee.is_stopping() {
                continue;
            }
            if !serial_watchdog_due(now_millis(), zigbee.serial_last_rx_ms(), idle_secs) {
                failures = 0;
                continue;
            }
            let probe =
                tokio::time::timeout(Duration::from_secs(12), zigbee.probe_serial()).await;
            match probe {
                Ok(Ok(_)) => {
                    zigbee.mark_serial_rx();
                    failures = 0;
                    zigbee
                        .logger()
                        .lock()
                        .unwrap()
                        .debug("Serial watchdog: coordinator probe succeeded", "z2m");
                }
                Ok(Err(error)) => {
                    failures += 1;
                    zigbee.logger().lock().unwrap().warning(
                        &format!(
                            "Serial watchdog: coordinator probe failed ({failures}/3): {error}"
                        ),
                        "z2m",
                    );
                }
                Err(_) => {
                    failures += 1;
                    zigbee.logger().lock().unwrap().warning(
                        &format!(
                            "Serial watchdog: coordinator probe timed out ({failures}/3) after {idle_secs}s without serial activity"
                        ),
                        "z2m",
                    );
                }
            }
            if failures >= 3 {
                zigbee.logger().lock().unwrap().error(
                    "Serial watchdog: serial link is unresponsive; exiting for procd respawn",
                    "z2m",
                );
                std::process::exit(1);
            }
        }
    });
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    z2m_rs::util::hil_evidence::init();
    zigbee_apiarist::utils::diagnostics::set_frame_hook(std::sync::Arc::new(|direction, bytes| {
        z2m_rs::util::hil_evidence::znp_frame(direction, bytes)
    }));
    zigbee_apiarist::utils::diagnostics::set_message_hook(std::sync::Arc::new(
        |direction, subsystem, command, payload| {
            z2m_rs::util::hil_evidence::znp_message(direction, subsystem, command, payload)
        },
    ));
    let data_path = data::get_path();
    let settings = Arc::new(Mutex::new(read_settings(&data_path)));
    z2m_rs::util::hil_evidence::lifecycle(
        "start",
        json!({
            "pid": std::process::id(),
            "dataPath": data_path.display().to_string(),
            "version": env!("CARGO_PKG_VERSION"),
        }),
    );

    // Upstream `onboard()`: brand-new installs and `Z2M_ONBOARD_FORCE_RUN` start
    // the onboarding server before the bridge comes up.
    let conf_exists = data_path.join("configuration.yaml").exists();
    let needs_server = std::env::var("Z2M_ONBOARD_NO_SERVER").is_err()
        && (std::env::var("Z2M_ONBOARD_FORCE_RUN").is_ok()
            || !conf_exists
            || settings
                .lock()
                .unwrap()
                .get()
                .get("onboarding")
                .and_then(Value::as_bool)
                .unwrap_or(false));
    if needs_server {
        let _ = settings.lock().unwrap().set_onboarding(true);
        // Windfront onboarding assets are deferred to OpenWrt packaging; the
        // handlers serve `/data`, `/submit` and `/submit-zip` and 404 the rest.
        let static_dir = windfront_assets_dir()
            .map(|dir| dir.join("onboarding"))
            .filter(|dir| dir.is_dir())
            .unwrap_or_else(|| data_path.join("onboarding"));
        if let Err(error) =
            onboarding::run_server(settings.clone(), data_path.clone(), static_dir).await
        {
            eprintln!("Failed to start onboarding server: {error}");
            std::process::exit(1);
        }
        *settings.lock().unwrap() = read_settings(&data_path);
    }

    let errors = settings.lock().unwrap().validate();
    if !errors.is_empty() {
        eprintln!(
            "Refusing to start because configuration is not valid, found the following errors:"
        );
        for error in &errors {
            eprintln!("- {error}");
        }
        let static_dir = windfront_assets_dir()
            .map(|dir| dir.join("onboarding"))
            .filter(|dir| dir.is_dir())
            .unwrap_or_else(|| data_path.join("onboarding"));
        let _ = onboarding::run_failure_server(errors, static_dir).await;
        return;
    }

    let applied = settings.lock().unwrap().get();
    let mut logger = Logger::new();
    // Test transcriptions (`winston_logs`/`console_writes`) must not retain
    // every log line in production; the real transports write as before.
    logger.record_transcript = false;
    logger.advanced = applied.clone();
    logger.init();
    let logger = Arc::new(Mutex::new(logger));

    let event_bus = Arc::new(Mutex::new(EventBus::new()));
    let zigbee = Zigbee::new(event_bus.clone(), settings.clone(), logger.clone());
    let state = Arc::new(Mutex::new(State::new(
        settings.clone(),
        event_bus.clone(),
        logger.clone(),
    )));
    let mut mqtt = Mqtt::new(event_bus.clone());
    // `attempted` is the upstream-test spy; in production it would retain
    // every published payload for the whole process lifetime.
    mqtt.spy = false;
    let mqtt = Arc::new(tokio::sync::Mutex::new(mqtt));
    let controller = Arc::new(Controller::new(
        event_bus,
        zigbee.clone(),
        state,
        mqtt,
        settings,
        logger,
    ));

    let weak = Arc::downgrade(&controller);
    controller.set_restart_callback(Arc::new(move || {
        let weak = weak.clone();
        Box::pin(async move {
            if let Some(controller) = weak.upgrade() {
                controller.stop(true, 0).await;
            }
        })
    }));
    controller.set_exit_callback(Arc::new(|code, _restart| {
        Box::pin(async move { std::process::exit(code) })
    }));

    match z2m_rs::converter::startup::install_from_env(&zigbee, &data_path, &applied).await {
        Ok(true) => controller
            .logger
            .lock()
            .unwrap()
            .info("Lazy converter runtime enabled", "z2m"),
        Ok(false) => {}
        Err(error) => controller
            .logger
            .lock()
            .unwrap()
            .error(&format!("Lazy converter runtime disabled: {error}"), "z2m"),
    }

    if let Err(error) = controller.start().await {
        z2m_rs::util::hil_evidence::lifecycle("start_failed", json!({"error": error}));
        controller.logger.lock().unwrap().error(&error, "z2m");
        controller.stop(false, 1).await;
        return;
    }
    z2m_rs::util::hil_evidence::bridge_state(
        "started",
        json!({
            "dataPath": data::get_path().display().to_string(),
        }),
    );

    spawn_serial_watchdog(zigbee.clone());
    spawn_memory_guard(controller.clone(), zigbee.clone());

    // Operational diagnostics: one bounded background task, no per-frame
    // allocation when diagnostics are disabled. The task and its counters are
    // not part of the normal product build.
    #[cfg(feature = "telemetry")]
    {
        let zigbee = zigbee.clone();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(std::time::Duration::from_secs(60));
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let mut snapshot = json!({});
                if let Some(dispatcher) = zigbee.converter_dispatcher() {
                    if let Some(runtime) = dispatcher.runtime_snapshot() {
                        snapshot = json!({
                            "admission_total": runtime.admission_total,
                            "pending_jobs": runtime.pending_jobs,
                            "running_jobs": runtime.running_jobs,
                            "waiting_jobs": runtime.waiting_jobs,
                            "active_timers": runtime.active_timers,
                            "heap_live_bytes": runtime.heap_live_bytes,
                            "heap_live_peak_bytes": runtime.heap_live_peak_bytes,
                            "submitted": runtime.submitted,
                            "completed": runtime.completed,
                            "failed": runtime.failed,
                            "host_timeouts": runtime.host_timeouts,
                            "host_request_backpressure": runtime.host_request_backpressure,
                            "response_backpressure": runtime.response_backpressure,
                            "gc_collections": runtime.gc_collections,
                            "gc_max_pause_ms": runtime.gc_max_pause_ms,
                        });
                    }
                }
                let (rss_kb, vm_kb) = process_memory();
                snapshot["rss_kb"] = json!(rss_kb);
                snapshot["vm_kb"] = json!(vm_kb);
                snapshot["diagnostics_dropped"] = json!(z2m_rs::util::hil_evidence::dropped());
                snapshot["telemetry_dropped"] =
                    json!(z2m_rs::util::hil_evidence::telemetry_dropped());
                snapshot["diagnostics_written"] =
                    json!(z2m_rs::util::hil_evidence::diagnostics_written());
                snapshot["telemetry_shipped"] =
                    json!(z2m_rs::util::hil_evidence::telemetry_shipped());
                snapshot["telemetry_failures"] =
                    json!(z2m_rs::util::hil_evidence::telemetry_failures());
                z2m_rs::util::hil_evidence::runtime_snapshot(snapshot);
            }
        });
    }

    if let Err(error) = tokio::signal::ctrl_c().await {
        controller.logger.lock().unwrap().error(
            &format!("Failed to listen for shutdown signal: {error}"),
            "z2m",
        );
    }
    z2m_rs::util::hil_evidence::lifecycle("stop", json!({"reason": "signal"}));
    controller.stop(false, 0).await;
}

/// Last-resort memory guard for the known steady VmSize climb. The converter
/// worker is restarted first (keeps MQTT/WebSocket alive); if memory stays
/// above the soft threshold the process exits gracefully so procd can respawn
/// it before the hard `ulimit -v` abort. Thresholds assume the 192 MiB service
/// cap added on 2026-12-10; see backups/20261205-telemetry/analysis-20261210.md.
fn spawn_memory_guard(controller: Arc<Controller>, zigbee: Arc<Zigbee>) {
    const SOFT_VM_KB: u64 = 180_224; // 176 MiB
    const HARD_VM_KB: u64 = 190_464; // 186 MiB
    const SOFT_RSS_KB: u64 = 122_880; // 120 MiB
    const HARD_RSS_KB: u64 = 133_120; // 130 MiB
    const WORKER_RESTART_INTERVAL: Duration = Duration::from_secs(600);

    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(10));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ticker.tick().await;
        let mut last_worker_restart = Instant::now()
            .checked_sub(WORKER_RESTART_INTERVAL)
            .unwrap_or_else(Instant::now);
        loop {
            ticker.tick().await;
            let (rss_kb, vm_kb) = process_memory();
            if vm_kb == 0 {
                continue;
            }
            if vm_kb >= HARD_VM_KB || rss_kb >= HARD_RSS_KB {
                let message = format!(
                    "Memory guard: VmSize {vm_kb} kB / RSS {rss_kb} kB reached the hard threshold; restarting the bridge"
                );
                controller.logger.lock().unwrap().error(&message, "z2m");
                z2m_rs::util::hil_evidence::lifecycle(
                    "memory_guard",
                    json!({
                        "action": "restart_process",
                        "vm_kb": vm_kb,
                        "rss_kb": rss_kb,
                    }),
                );
                controller.stop(true, 0).await;
                return;
            }
            if (vm_kb >= SOFT_VM_KB || rss_kb >= SOFT_RSS_KB)
                && last_worker_restart.elapsed() >= WORKER_RESTART_INTERVAL
            {
                let message = format!(
                    "Memory guard: VmSize {vm_kb} kB / RSS {rss_kb} kB above the soft threshold; restarting the converter worker"
                );
                controller.logger.lock().unwrap().warning(&message, "z2m");
                z2m_rs::util::hil_evidence::lifecycle(
                    "memory_guard",
                    json!({
                        "action": "restart_worker",
                        "vm_kb": vm_kb,
                        "rss_kb": rss_kb,
                    }),
                );
                if let Some(dispatcher) = zigbee.converter_dispatcher() {
                    match dispatcher.restart().await {
                        Ok(status) => controller
                            .logger
                            .lock()
                            .unwrap()
                            .info(&format!("Converter worker restart: {status:?}"), "z2m"),
                        Err(error) => controller
                            .logger
                            .lock()
                            .unwrap()
                            .error(&format!("Converter worker restart failed: {error}"), "z2m"),
                    }
                }
                last_worker_restart = Instant::now();
            }
        }
    });
}

fn process_memory() -> (u64, u64) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let mut rss = 0;
    let mut vm = 0;
    for line in status.lines() {
        if let Some(value) = line.strip_prefix("VmRSS:") {
            rss = value
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        } else if let Some(value) = line.strip_prefix("VmSize:") {
            vm = value
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        }
    }
    (rss, vm)
}

#[cfg(test)]
mod tests {
    use super::serial_watchdog_due;

    #[test]
    fn serial_watchdog_uses_the_configured_idle_window() {
        assert!(!serial_watchdog_due(1_000_000, 1_000_000, 600));
        assert!(serial_watchdog_due(1_600_000, 1_000_000, 600));
        assert!(serial_watchdog_due(1_000_000, 0, 600));
        assert!(!serial_watchdog_due(1_000_000, 0, 0));
    }
}
