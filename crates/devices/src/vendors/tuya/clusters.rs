//! herdsman-converters' Tuya custom clusters (`tuya.clusters.add*Cluster()` in `lib/tuya.ts`),
//! copied as herdsman declares them so `bridge/definitions` publishes the same attributes
//! (`write`, `max`, ..) and commands.

use serde_json::json;

use crate::CustomCluster;
use protocol::zcl::{buffalo, dt};

/// `addTuyaClosuresWindowCoveringCluster`
pub fn closures_window_covering() -> CustomCluster {
    CustomCluster::from_herdsman(json!({
        "name": "closuresWindowCovering",
        "ID": 0x0102,
        "attributes": {
            "tuyaMovingState": {"name": "tuyaMovingState", "ID": 0xf000, "type": dt::ENUM8, "write": true, "max": 0xff},
            "tuyaCalibration": {"name": "tuyaCalibration", "ID": 0xf001, "type": dt::ENUM8, "write": true, "max": 0xff},
            "tuyaMotorReversal": {"name": "tuyaMotorReversal", "ID": 0xf002, "type": dt::ENUM8, "write": true, "max": 0xff},
            "moesCalibrationTime": {"name": "moesCalibrationTime", "ID": 0xf003, "type": dt::UINT16, "write": true, "max": 0xffff},
            "tuyaSwitchType": {"name": "tuyaSwitchType", "ID": 0x8000, "type": dt::ENUM8, "write": true, "max": 0xff},
        },
        "commands": {},
        "commandsResponse": {},
    }))
}

/// `addTuyaGenBasicCluster`
pub(super) fn gen_basic() -> CustomCluster {
    CustomCluster::from_herdsman(json!({
        "name": "genBasic",
        "ID": 0x0000,
        "attributes": {},
        "commands": {
            "tuyaSetup": {"name": "tuyaSetup", "ID": 0xf0, "parameters": []},
        },
        "commandsResponse": {},
    }))
}

/// `addTuyaGenGroupsCluster`
pub(super) fn gen_groups() -> CustomCluster {
    CustomCluster::from_herdsman(json!({
        "name": "genGroups",
        "ID": 0x0004,
        "attributes": {},
        "commands": {
            "miboxerSetZones": {"name": "miboxerSetZones", "ID": 0xf0,
                                "parameters": [{"name": "zones", "type": buffalo::LIST_MIBOXER_ZONES}]},
        },
        "commandsResponse": {},
    }))
}

/// `addTuyaGenOnOffCluster`
pub(super) fn gen_on_off() -> CustomCluster {
    CustomCluster::from_herdsman(json!({
        "name": "genOnOff",
        "ID": 0x0006,
        "attributes": {
            "tuyaBacklightSwitch": {"name": "tuyaBacklightSwitch", "ID": 0x5000, "type": dt::ENUM8, "write": true, "max": 0xff},
            "tuyaBacklightMode": {"name": "tuyaBacklightMode", "ID": 0x8001, "type": dt::ENUM8, "write": true, "max": 0xff},
            "moesStartUpOnOff": {"name": "moesStartUpOnOff", "ID": 0x8002, "type": dt::ENUM8, "write": true, "max": 0xff},
            "tuyaOperationMode": {"name": "tuyaOperationMode", "ID": 0x8004, "type": dt::ENUM8, "write": true, "max": 0xff},
        },
        "commands": {
            "tuyaCountdown": {"name": "tuyaCountdown", "ID": 0xf0,
                              "parameters": [{"name": "data", "type": buffalo::BUFFER}]},
            "tuyaAction2": {"name": "tuyaAction2", "ID": 0xfc,
                            "parameters": [{"name": "value", "type": dt::UINT8, "max": 0xff}]},
            "tuyaAction": {"name": "tuyaAction", "ID": 0xfd, "parameters": [
                {"name": "value", "type": dt::UINT8, "max": 0xff},
                {"name": "data", "type": buffalo::BUFFER},
            ]},
        },
        "commandsResponse": {},
    }))
}

/// `addTuyaGenLevelCtrlCluster`
pub(super) fn gen_level_ctrl() -> CustomCluster {
    CustomCluster::from_herdsman(json!({
        "name": "genLevelCtrl",
        "ID": 0x0008,
        "attributes": {},
        "commands": {
            "moveToLevelTuya": {"name": "moveToLevelTuya", "ID": 0xf0, "parameters": [
                {"name": "level", "type": dt::UINT16, "max": 0xffff},
                {"name": "transtime", "type": dt::UINT16, "max": 0xffff},
            ]},
        },
        "commandsResponse": {},
    }))
}

/// `addTuyaLightingColorCtrlCluster`
pub(super) fn lighting_color_ctrl() -> CustomCluster {
    CustomCluster::from_herdsman(json!({
        "name": "lightingColorCtrl",
        "ID": 0x0300,
        "attributes": {
            "tuyaRgbMode": {"name": "tuyaRgbMode", "ID": 0xf000, "type": dt::UINT8, "write": true, "max": 0xff},
            "tuyaBrightness": {"name": "tuyaBrightness", "ID": 0xf001, "type": dt::UINT8, "write": true, "max": 0xff},
        },
        "commands": {
            "tuyaMoveToHueAndSaturationBrightness": {"name": "tuyaMoveToHueAndSaturationBrightness", "ID": 0x06, "parameters": [
                {"name": "hue", "type": dt::UINT8, "max": 0xff},
                {"name": "saturation", "type": dt::UINT8, "max": 0xff},
                {"name": "transtime", "type": dt::UINT16, "max": 0xffff},
                {"name": "brightness", "type": dt::UINT8, "max": 0xff},
            ]},
            "tuyaSetMinimumBrightness": {"name": "tuyaSetMinimumBrightness", "ID": 0xe0,
                                         "parameters": [{"name": "minimum", "type": dt::UINT16, "max": 0xffff}]},
            "tuyaMoveToHueAndSaturationBrightness2": {"name": "tuyaMoveToHueAndSaturationBrightness2", "ID": 0xe1, "parameters": [
                {"name": "hue", "type": dt::UINT16, "max": 0xffff},
                {"name": "saturation", "type": dt::UINT16, "max": 0xffff},
                {"name": "brightness", "type": dt::UINT16, "max": 0xffff},
            ]},
            "tuyaRgbMode": {"name": "tuyaRgbMode", "ID": 0xf0,
                            "parameters": [{"name": "enable", "type": dt::UINT8, "max": 0xff}]},
            "tuyaOnStartUp": {"name": "tuyaOnStartUp", "ID": 0xf9, "parameters": [
                {"name": "mode", "type": dt::UINT16, "max": 0xffff},
                {"name": "data", "type": buffalo::LIST_UINT8},
            ]},
            "tuyaDoNotDisturb": {"name": "tuyaDoNotDisturb", "ID": 0xfa,
                                 "parameters": [{"name": "enable", "type": dt::UINT8, "max": 0xff}]},
            "tuyaOnOffTransitionTime": {"name": "tuyaOnOffTransitionTime", "ID": 0xfb, "parameters": [
                {"name": "unknown", "type": dt::UINT8, "max": 0xff},
                {"name": "onTransitionTime", "type": buffalo::BIG_ENDIAN_UINT24},
                {"name": "offTransitionTime", "type": buffalo::BIG_ENDIAN_UINT24},
            ]},
        },
        "commandsResponse": {},
    }))
}

/// `addManuSpecificTuya2Cluster`
pub(super) fn manu_specific_tuya_2() -> CustomCluster {
    CustomCluster::from_herdsman(json!({
        "name": "manuSpecificTuya2",
        "ID": 0xe002,
        "attributes": {
            "alarmTemperatureMax": {"name": "alarmTemperatureMax", "ID": 0xd00a, "type": dt::INT16, "write": true, "min": -32768, "max": 32767},
            "alarmTemperatureMin": {"name": "alarmTemperatureMin", "ID": 0xd00b, "type": dt::INT16, "write": true, "min": -32768, "max": 32767},
            "alarmHumidityMax": {"name": "alarmHumidityMax", "ID": 0xd00d, "type": dt::INT16, "write": true, "min": -32768, "max": 32767},
            "alarmHumidityMin": {"name": "alarmHumidityMin", "ID": 0xd00e, "type": dt::INT16, "write": true, "min": -32768, "max": 32767},
            "alarmHumidity": {"name": "alarmHumidity", "ID": 0xd00f, "type": dt::ENUM8, "write": true, "max": 0xff},
            "alarmTemperature": {"name": "alarmTemperature", "ID": 0xd006, "type": dt::ENUM8, "write": true, "max": 0xff},
            "unknown": {"name": "unknown", "ID": 0xd010, "type": dt::UINT8, "write": true, "max": 0xff},
        },
        "commands": {},
        "commandsResponse": {},
    }))
}

/// `addManuSpecificTuya3Cluster`
pub(super) fn manu_specific_tuya_3() -> CustomCluster {
    CustomCluster::from_herdsman(json!({
        "name": "manuSpecificTuya3",
        "ID": 0xe001,
        "attributes": {
            "powerOnBehavior": {"name": "powerOnBehavior", "ID": 0xd010, "type": dt::ENUM8, "write": true, "max": 0xff},
            "switchMode": {"name": "switchMode", "ID": 0xd020, "type": dt::ENUM8, "write": true, "max": 0xff},
            "switchType": {"name": "switchType", "ID": 0xd030, "type": dt::ENUM8, "write": true, "max": 0xff},
        },
        "commands": {
            "setOptions1": {"name": "setOptions1", "ID": 0xe5,
                            "parameters": [{"name": "data", "type": buffalo::BUFFER}]},
            "setOptions2": {"name": "setOptions2", "ID": 0xe6,
                            "parameters": [{"name": "data", "type": buffalo::BUFFER}]},
            "setOptions3": {"name": "setOptions3", "ID": 0xe7,
                            "parameters": [{"name": "data", "type": buffalo::BUFFER}]},
        },
        "commandsResponse": {},
    }))
}

/// `addTuyaCommonPrivateCluster`
pub(super) fn manu_specific_tuya_4() -> CustomCluster {
    CustomCluster::from_herdsman(json!({
        "name": "manuSpecificTuya4",
        "ID": 0xe000,
        "attributes": {
            "random_timing": {"name": "random_timing", "ID": 0xd001, "type": dt::CHAR_STR, "write": true},
            "cycle_timing": {"name": "cycle_timing", "ID": 0xd002, "type": dt::CHAR_STR, "write": true},
            "inching": {"name": "inching", "ID": 0xd003, "type": dt::CHAR_STR, "write": true},
        },
        "commands": {
            "setRandomTiming": {"name": "setRandomTiming", "ID": 0xf7,
                                "parameters": [{"name": "payload", "type": buffalo::BUFFER}]},
            "setCycleTiming": {"name": "setCycleTiming", "ID": 0xf8,
                               "parameters": [{"name": "payload", "type": buffalo::BUFFER}]},
            "setInchingSwitch": {"name": "setInchingSwitch", "ID": 0xfb,
                                 "parameters": [{"name": "payload", "type": buffalo::BUFFER}]},
        },
        "commandsResponse": {},
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each cluster is in herdsman's shape (`from_herdsman` panics otherwise).
    #[test]
    fn clusters_read_from_herdsman_literals() {
        let all = [
            closures_window_covering(),
            gen_basic(),
            gen_groups(),
            gen_on_off(),
            gen_level_ctrl(),
            lighting_color_ctrl(),
            manu_specific_tuya_2(),
            manu_specific_tuya_3(),
            manu_specific_tuya_4(),
        ];
        let tuya3 = &all[7];
        assert!(
            tuya3
                .attributes
                .iter()
                .all(|a| a.write && a.max == Some(0xff))
        );
        assert_eq!(tuya3.commands.len(), 3);
        assert_eq!(all[5].commands.len(), 7);
    }
}
