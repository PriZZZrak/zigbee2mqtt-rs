//! Legrand / BTicino (herdsman-converters `lib/legrand.ts`): the manufacturer specific clusters
//! (`legrandExtend`), `onEvent` and the converters (`fzLegrand`, `tzLegrand`, in `converters`).

mod converters;

pub use converters::{
    fz_binary_input_moving, fz_binary_input_on_off, fz_cluster_fc01, fz_master_switch_center,
    fz_pilot_wire_mode, fz_power_alarm, fz_scenes, stop_poll_on_checkin, tz_auto_mode, tz_identify,
    tz_led_mode, tz_legrand_device_mode, tz_pilot_wire_mode, tz_power_alarm,
};

use crate::{Action, CustomCluster, EventHook, Extend, ZclAction};
use protocol::zcl::{buffalo, dt};
use serde_json::{Value as Json, json};

/// `Zcl.ManufacturerCode.LEGRAND_GROUP`
pub const MANUFACTURER_CODE: u16 = 0x1021;

/// `legrandOptions`: `{manufacturerCode: LEGRAND_GROUP, disableDefaultResponse: true}`.
fn legrand_options(action: ZclAction) -> Action {
    Action::Zcl(
        action
            .manufacturer(MANUFACTURER_CODE)
            .disable_default_response(true),
    )
}

/// `legrandExtend.addLegrandDevicesCluster()`: `manuSpecificLegrandDevices` (0xfc01).
pub fn devices_cluster() -> Extend {
    CustomCluster::from_herdsman(json!({
        "name": "manuSpecificLegrandDevices",
        "ID": 0xfc01,
        "manufacturerCode": MANUFACTURER_CODE,
        "attributes": {
            "deviceMode": {"name": "deviceMode", "ID": 0x0000, "type": dt::DATA16, "write": true},
            "ledInDark": {"name": "ledInDark", "ID": 0x0001, "type": dt::BOOL, "write": true},
            "ledIfOn": {"name": "ledIfOn", "ID": 0x0002, "type": dt::BOOL, "write": true},
        },
        "commands": {},
        "commandsResponse": {},
    }))
    .into()
}

/// `legrandExtend.addLegrandDevices2Cluster()`: `manuSpecificLegrandDevices2` (0xfc40, pilot
/// wire). Its `command0` is sent raw by [`tz_pilot_wire_mode`].
pub fn devices2_cluster() -> Extend {
    CustomCluster::from_herdsman(json!({
        "name": "manuSpecificLegrandDevices2",
        "ID": 0xfc40,
        "manufacturerCode": MANUFACTURER_CODE,
        "attributes": {
            "pilotWireMode": {"name": "pilotWireMode", "ID": 0x0000, "type": dt::ENUM8},
        },
        "commands": command0(),
        "commandsResponse": {},
    }))
    .into()
}

/// `legrandExtend.addLegrandDevices3Cluster()`: `manuSpecificLegrandDevices3` (0xfc41), only
/// `command0`, sent raw by [`tz_auto_mode`].
pub fn devices3_cluster() -> Extend {
    CustomCluster::from_herdsman(json!({
        "name": "manuSpecificLegrandDevices3",
        "ID": 0xfc41,
        "manufacturerCode": MANUFACTURER_CODE,
        "attributes": {},
        "commands": command0(),
        "commandsResponse": {},
    }))
    .into()
}

/// The `command0` of `manuSpecificLegrandDevices2` / `3`.
fn command0() -> Json {
    json!({"command0": {"name": "command0", "ID": 0, "parameters": [
        {"name": "data", "type": buffalo::BUFFER}]}})
}

/// `legrandExtend.addLegrandClosuresWindowCovering()`
pub fn closures_window_covering_cluster() -> Extend {
    let attribute = |name: &str, id: u16| {
        json!({"name": name, "ID": id, "type": dt::ENUM8,
               "manufacturerCode": MANUFACTURER_CODE, "write": true, "max": 0xff})
    };
    CustomCluster::from_herdsman(json!({
        "name": "closuresWindowCovering",
        "ID": 0x0102,
        "attributes": {
            "stepPositionLift": attribute("stepPositionLift", 0xf001),
            "calibrationMode": attribute("calibrationMode", 0xf002),
            "targetPositionTiltPercentage": attribute("targetPositionTiltPercentage", 0xf003),
            "stepPositionTilt": attribute("stepPositionTilt", 0xf004),
        },
        "commands": {},
        "commandsResponse": {},
    }))
    .into()
}

/// `legrandExtend.addLegrandHaElectricalMeasurement()`: the power alarm attributes.
pub fn ha_electrical_measurement_cluster() -> Extend {
    CustomCluster::from_herdsman(json!({
        "name": "haElectricalMeasurement",
        "ID": 0x0b04,
        "attributes": {
            "powerAlarmEnabled": {"name": "powerAlarmEnabled", "ID": 0xf001, "type": dt::BOOL,
                "manufacturerCode": MANUFACTURER_CODE, "write": true},
            "powerAlarmWhThreshold": {"name": "powerAlarmWhThreshold", "ID": 0xf002,
                "type": dt::INT16, "manufacturerCode": MANUFACTURER_CODE, "write": true},
        },
        "commands": {},
        "commandsResponse": {},
    }))
    .into()
}

/// `readInitialBatteryState` (`onEvent`): on `deviceAnnounce` read the battery voltage of
/// endpoint 1.
pub fn read_initial_battery_state() -> Extend {
    let read = ZclAction::read("genPowerCfg", ["batteryVoltage"]).endpoint(1);
    Extend {
        on_event: vec![EventHook::on_announce(vec![legrand_options(read)])],
        ..Default::default()
    }
}
