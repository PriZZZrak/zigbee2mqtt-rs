//! `legacy.fromZigbee.evanell_thermostat` and the `legacy.toZigbee.evanell_thermostat_*`
//! converters (Evanell EZ200).

use std::sync::Arc;

use super::super::super::CLUSTER;
use super::super::super::datapoints::data_value;
use super::super::{dp_of, dp_values};
use super::{actions, round_tenths, send_bool, send_enum, send_value, tz};
use crate::converters::fz;
use crate::number::number_json;
use crate::{FromZigbee, Payload, PayloadExt, ToZigbee, ZclMessage, command_types};
use protocol::js;

/// The `evanell*` datapoints.
mod dp {
    pub const MODE: u8 = 2;
    pub const HEATING_SETPOINT: u8 = 4;
    pub const LOCAL_TEMP: u8 = 5;
    pub const BATTERY: u8 = 6;
    pub const CHILD_LOCK: u8 = 8;
}

/// `legacy.fromZigbee.evanell_thermostat`: every datapoint of the message.
fn evanell(msg: &ZclMessage) -> Payload {
    let mut r = Payload::new();
    for dp_value in dp_values(msg) {
        let value = data_value(dp_value);
        match dp_of(dp_value) {
            Some(dp::CHILD_LOCK) => {
                r.set(
                    "child_lock",
                    if js::truthy(&value) { "LOCK" } else { "UNLOCK" },
                );
            }
            Some(dp::BATTERY) => r.set("battery", value),
            Some(dp::HEATING_SETPOINT) => {
                r.set(
                    "current_heating_setpoint",
                    number_json(js::number(&value) / 10.0),
                );
            }
            Some(dp::LOCAL_TEMP) => {
                r.set("local_temperature", number_json(js::number(&value) / 10.0));
            }
            Some(dp::MODE) => match value.as_u64() {
                Some(0) => r.set("system_mode", "auto"),
                Some(2) => r.set("system_mode", "heat"),
                Some(3) => r.set("system_mode", "off"),
                _ => tracing::warn!("Mode {value} is not recognized."),
            },
            _ => tracing::debug!("Unrecognized DP #{} with data {dp_value}", dp_value["dp"]),
        }
    }
    r
}

/// `legacy.fromZigbee.evanell_thermostat`
pub fn fz_evanell_thermostat() -> FromZigbee {
    let types = command_types(["dataResponse", "dataReport"]);
    fz(
        CLUSTER,
        types,
        vec![],
        Arc::new(|msg, _| Some(evanell(msg))),
    )
}

/// `legacy.toZigbee.evanell_thermostat_current_heating_setpoint`
pub fn tz_evanell_thermostat_current_heating_setpoint() -> ToZigbee {
    tz("current_heating_setpoint", |v| {
        send_value(dp::HEATING_SETPOINT, &round_tenths(v))
    })
}

/// `legacy.toZigbee.evanell_thermostat_system_mode`: anything but `off`, `heat`, `auto` does
/// nothing.
pub fn tz_evanell_thermostat_system_mode() -> ToZigbee {
    ToZigbee::new(["system_mode"]).on_set(|_, value, _| {
        let mode = match value.as_str() {
            Some("off") => Some(3),
            Some("heat") => Some(2),
            Some("auto") => Some(0),
            _ => None,
        };
        actions(
            mode.map(|m| send_enum(dp::MODE, m))
                .transpose()?
                .into_iter()
                .collect(),
        )
    })
}

/// `legacy.toZigbee.evanell_thermostat_child_lock`
pub fn tz_evanell_thermostat_child_lock() -> ToZigbee {
    tz("child_lock", |v| {
        send_bool(dp::CHILD_LOCK, v.as_str() == Some("LOCK"))
    })
}
