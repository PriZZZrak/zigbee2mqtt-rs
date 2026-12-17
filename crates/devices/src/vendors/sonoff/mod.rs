//! SONOFF (herdsman-converters `devices/sonoff.ts` `sonoffExtend`): eWeLink cluster extends.

mod eink;
pub mod energy;
mod helpers;
mod irrigation;
mod remote_source;
mod scenes;
mod schedule;
mod sensors;
mod switch;
pub mod thermostat;
mod time;

pub use eink::{current_weather_info_02ul, remote_sensor_data};
pub use irrigation::{
    Cyclic, cyclic_irrigation, irrigation_plan_remove, irrigation_plan_removed_report,
    irrigation_plan_settings_and_report, irrigation_schedule_status, manual_default_settings,
    rain_delay, rain_delay_end_datetime, read_swvzf_record, seasonal_watering_adjustment,
    tz_on_off_fixed_on_time, valve_abnormal_state, valve_alarm_settings, water_flow_unit,
};
pub use remote_source::snzb02dr2_remote_source;
pub use scenes::local_fast_scene_configuration;
pub use schedule::weekly_schedule;
pub use sensors::{
    occupancy_zone_enable, spatial_learning, temperature_humidity_calculated_values,
};
pub use switch::{
    detach_relay_action_event, detach_relay_mode_control, external_switch_actions,
    external_switch_trigger_mode, fault_code_mini_zb1gs, fault_code_mini_zb1gsp,
    inching_control_set, programmable_stepper_sequence,
};

use serde_json::json;

use crate::{Action, CustomCluster, Extend, ZclAction};
use model::database::DeviceRecord;
use protocol::zcl::{buffalo, dt};

pub const CLUSTER: &str = "customClusterEwelink";

/// `Zcl.ManufacturerCode.SHENZHEN_COOLKIT_TECHNOLOGY_CO_LTD`
pub const MANUFACTURER_CODE: u16 = 0x1286;

/// `sonoffExtend.addCustomClusterEwelink()`
pub fn ewelink_cluster() -> Extend {
    Extend {
        custom_clusters: vec![CustomCluster::from_herdsman(json!({
            "name": CLUSTER,
            "ID": 0xfc11,
            "attributes": {
                "networkLed": {"name": "networkLed", "ID": 0x0001, "type": dt::BOOL, "write": true},
                "backLight": {"name": "backLight", "ID": 0x0002, "type": dt::BOOL, "write": true},
                "faultCode": {"name": "faultCode", "ID": 0x0010, "type": dt::INT32, "write": true, "min": -2147483648},
                "radioPower": {"name": "radioPower", "ID": 0x0012, "type": dt::INT16, "write": true, "min": -32768},
                "radioPowerWithManuCode": {"name": "radioPowerWithManuCode", "ID": 0x0012, "type": dt::INT16,
                                           "manufacturerCode": MANUFACTURER_CODE, "write": true, "min": -32768},
                "delayedPowerOnState": {"name": "delayedPowerOnState", "ID": 0x0014, "type": dt::BOOL, "write": true},
                "delayedPowerOnTime": {"name": "delayedPowerOnTime", "ID": 0x0015, "type": dt::UINT16, "write": true, "max": 0xffff},
                "externalTriggerMode": {"name": "externalTriggerMode", "ID": 0x0016, "type": dt::UINT8, "write": true, "max": 0xff},
                "detachRelayMode": {"name": "detachRelayMode", "ID": 0x0017, "type": dt::BOOL, "write": true},
                "deviceWorkMode": {"name": "deviceWorkMode", "ID": 0x0018, "type": dt::UINT8, "write": true, "max": 0xff},
                "detachRelayMode2": {"name": "detachRelayMode2", "ID": 0x0019, "type": dt::BITMAP8, "write": true},
                "motorTravelCalibrationAction": {"name": "motorTravelCalibrationAction", "ID": 0x5001, "type": dt::UINT8, "write": true, "max": 0xff},
                "lackWaterCloseValveTimeout": {"name": "lackWaterCloseValveTimeout", "ID": 0x5011, "type": dt::UINT16, "write": true, "max": 0xffff},
                "motorTravelCalibrationStatus": {"name": "motorTravelCalibrationStatus", "ID": 0x5012, "type": dt::UINT8, "write": true, "max": 0xff},
                "motorRunStatus": {"name": "motorRunStatus", "ID": 0x5013, "type": dt::UINT8, "write": true, "max": 0xff},
                "singleSwitchMode": {"name": "singleSwitchMode", "ID": 0x6038, "type": dt::BOOL, "write": true},
                "acCurrentCurrentValue": {"name": "acCurrentCurrentValue", "ID": 0x7004, "type": dt::UINT32, "write": true, "max": 0xffff_ffff_u32},
                "acCurrentVoltageValue": {"name": "acCurrentVoltageValue", "ID": 0x7005, "type": dt::UINT32, "write": true, "max": 0xffff_ffff_u32},
                "acCurrentPowerValue": {"name": "acCurrentPowerValue", "ID": 0x7006, "type": dt::UINT32, "write": true, "max": 0xffff_ffff_u32},
                "outlet_control_protect": {"name": "outlet_control_protect", "ID": 0x7007, "type": dt::UINT8, "write": true, "max": 0xff},
                "energyToday": {"name": "energyToday", "ID": 0x7009, "type": dt::UINT32, "write": true, "max": 0xffff_ffff_u32},
                "energyMonth": {"name": "energyMonth", "ID": 0x700a, "type": dt::UINT32, "write": true, "max": 0xffff_ffff_u32},
                "energyYesterday": {"name": "energyYesterday", "ID": 0x700b, "type": dt::UINT32, "write": true, "max": 0xffff_ffff_u32},
                "setCalibrationAction": {"name": "setCalibrationAction", "ID": 0x001d, "type": dt::CHAR_STR, "write": true},
                "calibrationStatus": {"name": "calibrationStatus", "ID": 0x001e, "type": dt::UINT8, "write": true, "max": 0xff},
                "calibrationProgress": {"name": "calibrationProgress", "ID": 0x0020, "type": dt::UINT8, "write": true, "max": 0xff},
                "minBrightnessThreshold": {"name": "minBrightnessThreshold", "ID": 0x4001, "type": dt::UINT8, "write": true, "max": 0xff},
                "maxBrightnessThreshold": {"name": "maxBrightnessThreshold", "ID": 0x4002, "type": dt::UINT8, "write": true, "max": 0xff},
                "dimmingLightRate": {"name": "dimmingLightRate", "ID": 0x4003, "type": dt::UINT8, "write": true, "max": 0xff},
                "transitionTime": {"name": "transitionTime", "ID": 0x001f, "type": dt::UINT32, "write": true, "max": 0xffff_ffff_u32},
                "levelForCalibration": {"name": "levelForCalibration", "ID": 0x4006, "type": dt::UINT8},
                "programmableStepperSequence": {"name": "programmableStepperSequence", "ID": 0x0022, "type": dt::ARRAY, "write": true},
                "detachRelayActionEvent": {"name": "detachRelayActionEvent", "ID": 0x0028, "type": dt::UINT8},
            },
            "commands": {
                "protocolData": {"name": "protocolData", "ID": 0x01,
                                 "parameters": [{"name": "data", "type": buffalo::LIST_UINT8}]},
            },
            "commandsResponse": {},
        }))],
        ..Default::default()
    }
}

/// `firmwareSupportFeaturesVersion(version, "higher", {modelID})`
pub fn firmware_at_least(device: &DeviceRecord, version: &str, model_id: Option<&str>) -> bool {
    device.firmware_supports(version, true, model_id)
}

/// `ewelinkBattery()`: 3600/7200 reporting prevents disconnects
pub fn ewelink_battery() -> Extend {
    let mut args = crate::extends::BatteryArgs {
        voltage: true,
        voltage_reporting: true,
        ..Default::default()
    };
    args.percentage_reporting_config = Some(crate::extends::ReportingConfig {
        min: 3600,
        max: 7200,
        change: Some(2.0),
    });
    args.voltage_reporting_config = Some(crate::extends::ReportingConfig {
        min: 3600,
        max: 7200,
        change: Some(100.0),
    });
    crate::extends::battery(args)
}

/// `ewelinkAction()`: single / double / long press from genOnOff toggle / on / off
pub fn ewelink_action() -> Extend {
    Extend {
        exposes: vec![crate::exposes::presets::action(vec![
            json!("single"),
            json!("double"),
            json!("long"),
        ])],
        from_zigbee: vec![crate::converters::fz_ewelink_action()],
        configure: vec![Action::ForEachEndpoint {
            endpoints: crate::EndpointSelector::OutputCluster("genOnOff".into()),
            actions: vec![Action::Zcl(ZclAction::Bind {
                endpoint: None,
                cluster: "genOnOff".into(),
                to: None,
            })],
        }],
        ..Default::default()
    }
}
