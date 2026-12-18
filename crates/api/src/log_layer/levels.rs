//! `advanced.log_level` and `advanced.log_namespaced_levels`: the level each log namespace is
//! logged at (zigbee2mqtt's logger `cacheNamespacedLevel`).

use std::collections::BTreeMap;

use tracing_subscriber::EnvFilter;

use super::namespace_of;
use app::config::LogLevel;

/// The level of every namespace: `log_level`, or the most specific namespace of
/// `log_namespaced_levels` that covers it (`z2m::transport` covers `z2m::transport::mqtt`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Levels {
    level: LogLevel,
    /// (namespace, its module as a log target, level), of the namespaces zigbee2mqtt-rs has
    namespaced: Vec<(String, String, LogLevel)>,
}

impl Levels {
    /// One level for every namespace.
    pub(crate) fn new(level: LogLevel) -> Self {
        Self {
            level,
            namespaced: vec![],
        }
    }

    /// `level` with the namespaced levels whose namespace is one of `modules` (the crates'
    /// `LOG_MODULES`); the others are returned apart, to be reported.
    pub(crate) fn with_namespaces(
        level: LogLevel,
        namespaced: &BTreeMap<String, LogLevel>,
        modules: &[&str],
    ) -> (Self, Vec<String>) {
        let mut levels = Self::new(level);
        let mut unknown = vec![];
        for (namespace, &level) in namespaced {
            match modules
                .iter()
                .find(|m| namespace_of(m) == namespace.as_str())
            {
                // the root of every namespace
                Some(_) if namespace == "z2m" => levels.level = level,
                Some(module) => {
                    (levels.namespaced).push((namespace.clone(), module.to_string(), level));
                }
                None => unknown.push(namespace.clone()),
            }
        }
        (levels, unknown)
    }

    /// The level of the records of `target`.
    pub(crate) fn of(&self, target: &str) -> LogLevel {
        let namespace = namespace_of(target);
        let covers = |ns: &str| {
            (namespace.strip_prefix(ns))
                .is_some_and(|rest| rest.is_empty() || rest.starts_with("::"))
        };
        (self.namespaced.iter())
            .filter(|(ns, _, _)| covers(ns))
            .max_by_key(|(ns, _, _)| ns.len())
            .map_or(self.level, |(_, _, level)| *level)
    }

    /// The same levels as a filter of the log's outputs (console, file, syslog): a directive
    /// matches the targets its text begins with, so `zigbee2mqtt_rs` covers every crate.
    pub(crate) fn filter(&self) -> EnvFilter {
        let directives: Vec<String> = std::iter::once(("zigbee2mqtt_rs", self.level))
            .chain((self.namespaced.iter()).map(|(_, target, level)| (target.as_str(), *level)))
            .map(|(target, level)| format!("{target}={}", directive(level)))
            .collect();
        EnvFilter::new(directives.join(","))
    }
}

/// A level as a filter directive.
fn directive(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Error => "error",
        LogLevel::Warning => "warn",
        LogLevel::Info => "info",
        LogLevel::Debug => "debug",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODULES: &[&str] = &[
        "zigbee2mqtt_rs",
        "zigbee2mqtt_rs::runtime",
        "zigbee2mqtt_rs_transport",
        "zigbee2mqtt_rs_transport::mqtt",
        "zigbee2mqtt_rs_adapter",
        "zigbee2mqtt_rs_adapter::ezsp",
    ];

    fn levels(namespaced: &[(&str, LogLevel)]) -> (Levels, Vec<String>) {
        let map = (namespaced.iter())
            .map(|(ns, l)| (ns.to_string(), *l))
            .collect();
        Levels::with_namespaces(LogLevel::Info, &map, MODULES)
    }

    /// zigbee2mqtt's logger: a namespace takes the level of the most specific namespace set
    /// above it, else `log_level`.
    #[test]
    fn the_most_specific_namespace_wins() {
        let (l, unknown) = levels(&[
            ("z2m::transport", LogLevel::Warning),
            ("z2m::transport::mqtt", LogLevel::Debug),
            ("z2m::adapter::ezsp", LogLevel::Error),
        ]);
        assert!(unknown.is_empty());
        assert_eq!(
            l.of("zigbee2mqtt_rs_transport::mqtt::client"),
            LogLevel::Debug
        );
        assert_eq!(
            l.of("zigbee2mqtt_rs_transport::websocket"),
            LogLevel::Warning
        );
        assert_eq!(
            l.of("zigbee2mqtt_rs_adapter::ezsp::startup"),
            LogLevel::Error
        );
        assert_eq!(l.of("zigbee2mqtt_rs_adapter::znp"), LogLevel::Info);
        assert_eq!(l.of("zigbee2mqtt_rs_api::bridge"), LogLevel::Info);
    }

    /// `z2m` is above every namespace: it sets the level of all of them, like `log_level`.
    #[test]
    fn z2m_covers_every_crate() {
        let (l, _) = levels(&[("z2m", LogLevel::Error)]);
        assert_eq!(l, Levels::new(LogLevel::Error));
        assert_eq!(l.of("zigbee2mqtt_rs_api::bridge"), LogLevel::Error);
        assert_eq!(l.of("zigbee2mqtt_rs::runtime"), LogLevel::Error);
    }

    /// zigbee2mqtt's names, typos and modules zigbee2mqtt-rs doesn't have are left out.
    #[test]
    fn unknown_namespaces_are_returned_apart() {
        let (l, unknown) = levels(&[
            ("z2m:mqtt", LogLevel::Debug),
            ("z2m::transport::mqqt", LogLevel::Debug),
            ("zigbee2mqtt_rs_transport::mqtt", LogLevel::Debug),
            ("z2m::runtime", LogLevel::Debug),
        ]);
        assert_eq!(
            unknown,
            [
                "z2m::transport::mqqt",
                "z2m:mqtt",
                "zigbee2mqtt_rs_transport::mqtt"
            ]
        );
        assert_eq!(l, levels(&[("z2m::runtime", LogLevel::Debug)]).0);
    }

    #[test]
    fn the_filter_has_a_directive_per_namespace() {
        let (l, _) = levels(&[
            ("z2m", LogLevel::Warning),
            ("z2m::transport::mqtt", LogLevel::Debug),
        ]);
        assert_eq!(
            l.filter().to_string(),
            EnvFilter::new("zigbee2mqtt_rs=warn,zigbee2mqtt_rs_transport::mqtt=debug").to_string()
        );
    }
}
