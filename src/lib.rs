//! zigbee2mqtt-rs: [zigbee2mqtt](https://www.zigbee2mqtt.io) reimplemented in Rust, as a single
//! small binary for EmberZNet and Z-Stack coordinators.
//!
//! It speaks the same MQTT and WebSocket API as zigbee2mqtt (topics, payloads, the
//! `bridge/*` requests), so its web UI and Home Assistant work unchanged, and it reads and
//! writes zigbee2mqtt's `configuration.yaml` and `database.db`. Device definitions are ported
//! from zigbee-herdsman-converters to Rhai scripts.
//!
//! This is a program, not a library: install it with `cargo install zigbee2mqtt-rs` or use the
//! Docker image. Installation, configuration and the list of supported devices are in the
//! documentation: <https://founek2.github.io/zigbee2mqtt-rs/>. This crate's library only holds
//! what its binaries share; its API can change in any release.
//!
//! # Layers
//!
//! Each layer is a crate of the workspace, from the wire up (each one only depends on the ones
//! above it):
//!
//! * `protocol` (the `zigbee2mqtt-rs-protocol` crate) — pure ZCL / ZDO / OTA codecs, shared
//!   domain types (`protocol::types`), JavaScript semantics (`protocol::js`)
//! * `model` (the `zigbee2mqtt-rs-model` crate) — the zigbee-herdsman `database.db` records
//!   (`model::database`) and shared helpers (`model::util`)
//! * `adapter` (the `zigbee2mqtt-rs-adapter` crate) — the coordinator: the `Adapter` trait,
//!   EmberZNet (EZSP) and Z-Stack (ZNP)
//! * `devices` (the `zigbee2mqtt-rs-devices` crate in `crates/devices/`) — device definitions and
//!   converters (Rhai scripts + native converters)
//! * `zigbee` (the `zigbee2mqtt-rs-zigbee` crate) — the Zigbee core (`Zigbee`): the device
//!   database, interview, requests, converter dispatch, groups, timers; it emits
//!   `zigbee::CoreEvent`s through its host
//! * `app` (the `zigbee2mqtt-rs-app` crate) — the application (`App`): names, options,
//!   settings (`app::config`), state, persistence; it implements the core's `Host`, emits the
//!   `app::Event`s and hosts the extensions
//! * `api` (the `zigbee2mqtt-rs-api` crate) — the zigbee2mqtt `bridge/*` API and Home Assistant
//!   discovery on the message bus (`api::bus`)
//! * `transport` (the `zigbee2mqtt-rs-transport` crate) — MQTT and the frontend WebSocket
//! * [`runtime`] — wiring it all together, and telling systemd about it ([`sd_notify`])

pub mod failure;
pub mod runtime;
pub mod sd_notify;

/// Validating device definition scripts (`zigbee2mqtt-rs --validate`).
pub use devices::validate;

/// The definition payload of devices (the `print-definition` binary).
pub use devices::print as print_definition;
