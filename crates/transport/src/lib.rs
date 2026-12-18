//! The transports of zigbee2mqtt-rs: MQTT, and the WebSocket API with the web UI.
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
//! This is the top layer. It carries the messages of the `api` crate's bus, and knows nothing
//! topic specific beyond `base_topic`.
//!
//! * [`mqtt`]: the MQTT client (MQTT 3.1.1 or 5, TLS with rustls): publishes under `base_topic`
//!   and forwards requests.
//! * [`websocket`]: the web UI's static files and the WebSocket API at `<base_url>/api`, which
//!   carries the same topics without `base_topic`.

pub mod mqtt;
pub mod websocket;

zigbee2mqtt_rs_derive::log_modules!();
