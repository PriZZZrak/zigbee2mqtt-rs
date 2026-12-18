//! The zigbee2mqtt API of zigbee2mqtt-rs: the `bridge/*` requests and topics, device and group
//! topics, and Home Assistant discovery.
//!
//! <div class="warning">
//!
//! This crate is internal to [zigbee2mqtt-rs](https://github.com/founek2/zigbee2mqtt-rs) and
//! is published only as a part of it. Its API can have breaking changes in any release, and its
//! versions don't follow semantic versioning. Don't depend on it directly.
//!
//! </div>
//!
//! # Role in zigbee2mqtt-rs
//!
//! zigbee2mqtt-rs is built in layers, each a crate that depends only on the ones before it:
//! `protocol` → `model` → `adapter` → `devices` → `zigbee` → `app` → `api` → `transport`.
//!
//! This crate makes zigbee2mqtt-rs look like zigbee2mqtt from the outside, so that the
//! zigbee2mqtt web UI, Home Assistant and users' scripts work unchanged.
//!
//! * [`Bridge`]: parses `bridge/request/*` and answers with zigbee2mqtt's payloads and error
//!   texts; publishes `bridge/info`, `bridge/devices`, `bridge/groups`, `bridge/definitions` and
//!   the device and group state; handles `<name>/set` and `<name>/get`.
//! * [`homeassistant`]: Home Assistant MQTT discovery, an extension the application hosts.
//! * [`bus`]: the message bus between this crate and the transports, independent of them.
//!   Payloads are serialized as zigbee2mqtt does (sorted keys, JavaScript numbers).
//! * [`log_layer`]: log records forwarded to `bridge/logging` and the web UI.
//! * [`log_output`]: the log's console, file and syslog outputs (`advanced.log_output`).
//!
//! Requests are short: they resolve names, then call the application or the Zigbee core. The
//! Zigbee work itself (frames, retries, ZCL encoding) is in the `zigbee` crate.

mod backup;
mod bridge;
pub mod bus;
mod entity;
mod error;
mod health;
pub mod homeassistant;
pub mod log_layer;
pub mod log_output;
mod networkmap;
mod requests;
mod sysinfo;

pub use bridge::{Bridge, Z2M_VERSION};

zigbee2mqtt_rs_derive::log_modules!();
