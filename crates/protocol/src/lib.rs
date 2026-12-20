//! The Zigbee wire formats of zigbee2mqtt-rs (ZCL, ZDO, Green Power, install codes), the types
//! shared by every layer, and JavaScript semantics.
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
//! This is the bottom layer, and it is pure: no I/O, no async, no state.
//!
//! * [`zcl`]: the Zigbee Cluster Library: the frame header, the data types, the global commands
//!   and zigbee-herdsman's cluster table, which gives attributes and commands the names
//!   zigbee2mqtt's converters use.
//! * [`zdo`]: Zigbee Device Object requests and responses: interviewing, binding and removing
//!   devices.
//! * [`green_power`]: Green Power frames, pairing and their security.
//! * [`install_code`]: install codes and the link keys derived from them.
//! * [`ota`]: the command and status IDs of the OTA upgrade cluster.
//! * [`pace`]: how long the program's own pauses take (shorter in tests).
//! * [`types`]: types every layer shares: [`types::Ieee`], [`types::EntityId`] (a device or a
//!   group), [`types::OnOff`], ....
//! * [`js`]: JavaScript semantics on JSON values (coercion, number formatting, Node's `Buffer`),
//!   so that code ported from zigbee2mqtt gives the same results.

pub mod green_power;
pub mod install_code;
pub mod js;
pub mod ota;
pub mod pace;
pub mod types;
pub mod zcl;
pub mod zdo;
