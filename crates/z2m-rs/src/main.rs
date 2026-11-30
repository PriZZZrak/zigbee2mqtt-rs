// Original: .upstream/zigbee2mqtt/index.js (entrypoint)
// Upstream revision: zigbee2mqtt 2.14.3 (3c841fdf).

use std::sync::{Arc, Mutex};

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
    let mqtt = Arc::new(tokio::sync::Mutex::new(Mqtt::new(event_bus.clone())));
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

    // Operational diagnostics: one bounded background task, no per-frame
    // allocation when diagnostics are disabled.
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
