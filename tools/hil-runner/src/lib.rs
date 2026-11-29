//! Bounded HIL session runner.
//!
//! The runner switches the router from Node.js to the Rust bridge, watches the
//! session for a bounded window, and always restores Node.js. It never polls a
//! sleepy device and never changes network, reporting or device settings.
//!
//! Safety invariants enforced by the state machine:
//! - Node.js and the Rust bridge never hold the serial port together;
//! - preflight verifies backups, free space, the Node baseline and a clean
//!   serial port before anything is stopped;
//! - every fatal condition (Rust crash, the port lost or duplicated, bridge
//!   offline, network mismatch, disk exhaustion, configuration change) aborts
//!   the observation window and rolls back;
//! - the deadline is internal, independent of the SSH session;
//! - `recover` rolls back a session interrupted by a reboot/host loss.

pub mod config;
pub mod env;
pub mod hook;
pub mod mock;
pub mod model;
pub mod runner;
pub mod system;

pub use config::Config;
pub use env::{BridgeSnapshot, Clock, Environment, Event, Holder, ServiceAction, SystemClock};
pub use hook::{check as check_hook, install as install_hook};
pub use mock::{
    Fault, MockClock, MockEnv, Scripted, bridge_publish, bridge_publish_without_report, fault,
    publication, raw, raw_unknown_ieee, retained_publication, sensor_measurement,
};
pub use model::{
    DataQuality, DeviceInfo, Latency, Phase, RollbackStatus, SessionReport, SessionState, Verdict,
};
pub use runner::{Runner, collect_evidence, create_backup, iso8601, recover};
pub use system::SystemEnv;
