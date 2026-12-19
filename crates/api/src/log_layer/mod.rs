//! `bridge/logging`: a tracing layer forwarding log records to the bus, and the levels of the
//! log ([`LogLevelControl`]).

use std::borrow::Cow;
use std::sync::Arc;

use parking_lot::RwLock;
use tokio::sync::{mpsc, watch};
use tracing_subscriber::{EnvFilter, Registry, reload};

use crate::bus::Bus;
use app::config::{AdvancedSettings, LogLevel, Settings};
use levels::Levels;

mod levels;

/// The console filter for a zigbee2mqtt `advanced.log_level`.
pub fn level_filter(level: LogLevel) -> EnvFilter {
    Levels::new(level).filter()
}

/// Changes the levels of the log's outputs and of `bridge/logging` while running (zigbee2mqtt
/// `logger.setLevel` / `setNamespacedLevels`): `advanced.log_level` and
/// `advanced.log_namespaced_levels`.
pub struct LogLevelControl {
    /// the outputs' filter (`None` in tests, and when `RUST_LOG` sets it)
    console: Option<reload::Handle<EnvFilter, Registry>>,
    bus: Arc<RwLock<Levels>>,
    /// the log targets of zigbee2mqtt-rs, the namespaces `log_namespaced_levels` knows
    modules: Vec<&'static str>,
}

impl LogLevelControl {
    /// `modules`: every crate's `LOG_MODULES`.
    pub fn new(
        console: Option<reload::Handle<EnvFilter, Registry>>,
        bus: &BusLogLayer,
        modules: Vec<&'static str>,
    ) -> Self {
        let bus = bus.levels.clone();
        Self {
            console,
            bus,
            modules,
        }
    }

    /// Applies the levels of `advanced`; a namespace zigbee2mqtt-rs doesn't have is reported.
    fn set(&self, advanced: &AdvancedSettings) {
        let (levels, unknown) = Levels::with_namespaces(
            advanced.log_level,
            &advanced.log_namespaced_levels,
            &self.modules,
        );
        for namespace in unknown {
            tracing::warn!(
                "Unknown log namespace '{namespace}' in advanced.log_namespaced_levels, ignored"
            );
        }
        if let Some(handle) = &self.console
            && let Err(e) = handle.reload(levels.filter())
        {
            tracing::warn!("Changing the log level failed: {e}");
        }
        *self.bus.write() = levels;
    }

    /// Applies the levels now and every change of them (`bridge/request/options`) right away.
    pub fn follow(self, mut settings: watch::Receiver<Arc<Settings>>) {
        let levels = |s: &Settings| {
            let a = &s.advanced;
            (a.log_level, a.log_namespaced_levels.clone())
        };
        let mut applied = levels(&settings.borrow_and_update());
        self.set(&settings.borrow().advanced);
        tokio::spawn(async move {
            while settings.changed().await.is_ok() {
                let current = settings.borrow_and_update().clone();
                if levels(&current) != applied {
                    applied = levels(&current);
                    self.set(&current.advanced);
                }
            }
        });
    }
}

/// The namespace of a log target: the module path with the crate `zigbee2mqtt_rs_<name>` as
/// `z2m::<name>` and the program's own `zigbee2mqtt_rs` as `z2m`
/// (`zigbee2mqtt_rs_transport::mqtt` is `z2m::transport::mqtt`). Other crates' targets stay as
/// they are.
fn namespace_of(target: &str) -> Cow<'_, str> {
    let Some(rest) = target.strip_prefix("zigbee2mqtt_rs") else {
        return Cow::Borrowed(target);
    };
    if let Some(name) = rest.strip_prefix('_') {
        Cow::Owned(format!("z2m::{name}"))
    } else if rest.is_empty() || rest.starts_with("::") {
        Cow::Owned(format!("z2m{rest}"))
    } else {
        Cow::Borrowed(target)
    }
}

/// Forwards log records to `bridge/logging`, as zigbee2mqtt's logger words them:
/// `<namespace>: <message>`, the namespace from the module ([`namespace_of`]) or the record's
/// `ns` field (`tracing::info!(ns = "zhc:tz", ..)`).
///
/// Like zigbee2mqtt's `bridge` extension, records above their namespace's level
/// (`advanced.log_level`, `advanced.log_namespaced_levels`) are dropped, and debug records are
/// forwarded only with `advanced.log_debug_to_mqtt_frontend`.
pub struct BusLogLayer {
    tx: mpsc::UnboundedSender<(String, String)>,
    levels: Arc<RwLock<Levels>>,
    debug: bool,
}

impl BusLogLayer {
    /// `log_level` and `debug` (`log_debug_to_mqtt_frontend`) from the settings; the
    /// namespaced levels come with [`LogLevelControl::follow`].
    pub fn new(
        tx: mpsc::UnboundedSender<(String, String)>,
        log_level: LogLevel,
        debug: bool,
    ) -> Self {
        let levels = Arc::new(RwLock::new(Levels::new(log_level)));
        Self { tx, levels, debug }
    }

    fn forwards(&self, metadata: &tracing::Metadata<'_>) -> bool {
        let level = match *metadata.level() {
            tracing::Level::ERROR => LogLevel::Error,
            tracing::Level::WARN => LogLevel::Warning,
            tracing::Level::INFO => LogLevel::Info,
            tracing::Level::DEBUG if self.debug => LogLevel::Debug,
            _ => return false,
        };
        metadata.target().starts_with("zigbee2mqtt_rs")
            && level <= self.levels.read().of(metadata.target())
    }
}

/// The fields `tracing-log` adds to the event of a record of the `log` crate (rumqttc, rustls):
/// `log.target`, `log.module_path`, `log.file` and `log.line`.
const LOG_FIELDS: &str = "log.";

/// The message, the namespace (`ns`) and the other fields of a log record.
#[derive(Default)]
pub(crate) struct MessageVisitor {
    pub(crate) message: String,
    namespace: Option<String>,
    /// the target of a record of the `log` crate, whose event has the target `log`
    log_target: Option<String>,
    /// the other fields, as tracing's formatter writes them (` name=value`)
    pub(crate) fields: String,
}

impl tracing::field::Visit for MessageVisitor {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        match field.name() {
            "message" => self.message = format!("{value:?}"),
            "ns" => self.namespace = Some(format!("{value:?}").trim_matches('"').to_string()),
            name if name.starts_with(LOG_FIELDS) => {}
            name => self.fields += &format!(" {name}={value:?}"),
        }
    }
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        match field.name() {
            "message" => self.message = value.to_string(),
            "ns" => self.namespace = Some(value.to_string()),
            "log.target" => self.log_target = Some(value.to_string()),
            name if name.starts_with(LOG_FIELDS) => {}
            name => self.fields += &format!(" {name}={value:?}"),
        }
    }
}

impl MessageVisitor {
    /// The fields of `event`.
    pub(crate) fn record(event: &tracing::Event<'_>) -> Self {
        let mut v = Self::default();
        event.record(&mut v);
        v
    }

    /// The record's namespace: its `ns` field, else [`namespace_of`] its target (the one of the
    /// `log` crate's record when it comes from there).
    pub(crate) fn namespace<'a>(&'a self, event: &tracing::Event<'a>) -> Cow<'a, str> {
        match &self.namespace {
            Some(ns) => Cow::Borrowed(ns),
            None => {
                let target = self.log_target.as_deref();
                namespace_of(target.unwrap_or(event.metadata().target()))
            }
        }
    }

    /// The record's line, as zigbee2mqtt's logger words it (`logger.log`:
    /// `${namespace}: ${message}`).
    pub(crate) fn of(event: &tracing::Event<'_>) -> String {
        let v = Self::record(event);
        format!("{}: {}", v.namespace(event), v.message)
    }
}

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for BusLogLayer {
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        if !self.forwards(event.metadata()) {
            return;
        }
        let level = *event.metadata().level();
        let line = MessageVisitor::of(event);
        let level = match level {
            tracing::Level::ERROR => "error",
            tracing::Level::WARN => "warning",
            tracing::Level::INFO => "info",
            _ => "debug",
        };
        let _ = self.tx.send((level.to_string(), line));
    }
}

pub fn spawn_log_forwarder(bus: Arc<Bus>, mut rx: mpsc::UnboundedReceiver<(String, String)>) {
    tokio::spawn(async move {
        while let Some((level, message)) = rx.recv().await {
            bus.log(&level, &message);
        }
    });
}

#[cfg(test)]
mod tests {
    use tracing_subscriber::layer::SubscriberExt;

    use super::*;

    /// `bridge/logging` messages carry the namespace: the module's, or the record's `ns`.
    #[test]
    fn messages_carry_the_namespace() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let subscriber =
            tracing_subscriber::registry().with(BusLogLayer::new(tx, LogLevel::Info, false));
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!("Successfully renamed");
            tracing::info!(ns = "zhc:tz", "Read result of 'genBasic': {{}}");
            tracing::debug!("not forwarded");
        });
        assert_eq!(
            rx.try_recv().unwrap(),
            (
                "info".into(),
                "z2m::api::log_layer::tests: Successfully renamed".into()
            )
        );
        assert_eq!(
            rx.try_recv().unwrap(),
            (
                "info".into(),
                "zhc:tz: Read result of 'genBasic': {}".into()
            )
        );
        assert!(rx.try_recv().is_err());
    }

    /// A module's namespace is its path with the crate shortened to `z2m`.
    #[test]
    fn namespaces_are_the_module_paths() {
        for (target, ns) in [
            ("zigbee2mqtt_rs_adapter", "z2m::adapter"),
            (
                "zigbee2mqtt_rs_adapter::ezsp::startup",
                "z2m::adapter::ezsp::startup",
            ),
            ("zigbee2mqtt_rs_transport::mqtt", "z2m::transport::mqtt"),
            ("zigbee2mqtt_rs", "z2m"),
            ("zigbee2mqtt_rs::runtime", "z2m::runtime"),
            ("zigbee2mqtt_rsx", "zigbee2mqtt_rsx"),
            ("rsezsp::ash::state", "rsezsp::ash::state"),
        ] {
            assert_eq!(namespace_of(target), ns, "{target}");
        }
    }

    fn forwarded(log_level: LogLevel, debug: bool) -> Vec<String> {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let subscriber =
            tracing_subscriber::registry().with(BusLogLayer::new(tx, log_level, debug));
        tracing::subscriber::with_default(subscriber, || {
            tracing::error!("e");
            tracing::warn!("w");
            tracing::info!("i");
            tracing::debug!("d");
            tracing::trace!("t");
        });
        std::iter::from_fn(|| rx.try_recv().ok())
            .map(|(level, _)| level)
            .collect()
    }

    /// zigbee2mqtt `bridge.ts` `bridgeOptions`: `logger.setLevel` with the new `log_level`.
    #[tokio::test]
    async fn a_changed_log_level_applies_right_away() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let layer = BusLogLayer::new(tx, LogLevel::Info, true);
        let (settings, follow) = watch::channel(Arc::new(Settings::default()));
        LogLevelControl::new(None, &layer, crate::LOG_MODULES.to_vec()).follow(follow);
        let _default = tracing::subscriber::set_default(tracing_subscriber::registry().with(layer));
        tracing::debug!("before");
        let mut changed = Settings::default();
        changed.advanced.log_level = LogLevel::Debug;
        settings.send_replace(Arc::new(changed));
        tokio::task::yield_now().await;
        tracing::debug!("after");
        let lines: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok())
            .map(|(_, line)| line)
            .collect();
        assert_eq!(lines, ["z2m::api::log_layer::tests: after"]);
    }

    /// `log_namespaced_levels` applies to `bridge/logging` right away: a namespace logs at its
    /// own level; one zigbee2mqtt-rs doesn't have is reported and changes nothing.
    #[tokio::test]
    async fn namespaced_levels_apply_right_away() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let layer = BusLogLayer::new(tx, LogLevel::Info, true);
        let (settings, follow) = watch::channel(Arc::new(Settings::default()));
        LogLevelControl::new(None, &layer, crate::LOG_MODULES.to_vec()).follow(follow);
        let _default = tracing::subscriber::set_default(tracing_subscriber::registry().with(layer));
        let mut changed = Settings::default();
        changed.advanced.log_namespaced_levels = [
            ("z2m::api::log_layer".to_string(), LogLevel::Warning),
            ("z2m::api::log_layer::nope".to_string(), LogLevel::Debug),
        ]
        .into();
        settings.send_replace(Arc::new(changed));
        tokio::task::yield_now().await;
        tracing::info!("dropped");
        tracing::warn!("kept");
        tracing::info!(target: "zigbee2mqtt_rs_api::bridge", "another namespace");
        let lines: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok())
            .map(|(_, line)| line)
            .collect();
        assert_eq!(
            lines,
            [
                "z2m::api::log_layer: Unknown log namespace 'z2m::api::log_layer::nope' \
                 in advanced.log_namespaced_levels, ignored",
                "z2m::api::log_layer::tests: kept",
                "z2m::api::bridge: another namespace",
            ]
        );
    }

    /// zigbee2mqtt `bridge.ts`: the transport hangs off the logger, so records above
    /// `log_level` never reach `bridge/logging`, and debug ones only with
    /// `log_debug_to_mqtt_frontend`.
    #[test]
    fn follows_log_level_and_debug_to_frontend() {
        assert_eq!(
            forwarded(LogLevel::Info, false),
            ["error", "warning", "info"]
        );
        assert_eq!(forwarded(LogLevel::Warning, false), ["error", "warning"]);
        assert_eq!(
            forwarded(LogLevel::Debug, false),
            ["error", "warning", "info"]
        );
        assert_eq!(
            forwarded(LogLevel::Info, true),
            ["error", "warning", "info"]
        );
        assert_eq!(
            forwarded(LogLevel::Debug, true),
            ["error", "warning", "info", "debug"]
        );
    }
}
