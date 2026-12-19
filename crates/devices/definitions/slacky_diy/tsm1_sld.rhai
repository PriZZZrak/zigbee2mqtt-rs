// Slacky-DIY TSM1-SlD — Tuya switch module 1 gang with custom firmware
// Port of the zigbee-herdsman-converters definition (src/devices/slacky_diy.ts, "TSM1-SlD").

import "local";

device(#{
    zigbee_model: ["TSM1-0025-SlD", "TSM1-SlD"],
    model: "TSM1-SlD",
    vendor: "Slacky-DIY",
    description: "Tuya switch module 1 gang with custom firmware",
    ota: true,

    extend: [
        custom_cluster("genOnOffSwitchCfg", 7, #{ "customSwitchType": #{ id: 61440, type: 48, write: true, max: 255 }, "customRelayControl": #{ id: 61441, type: 48, write: true, max: 255 }, "customDeviceModelNumber": #{ id: 61442, type: 48, write: true, max: 255 } }),
        custom_cluster("genLevelCtrl", 8, #{ "minLevel": #{ id: 2, type: 32, write: true, max: 255 }, "maxLevel": #{ id: 3, type: 32, write: true, max: 255 } }),
        text(#{ name: "model_number", cluster: "genBasic", attribute: "productLabel", access: "STATE_GET", description: "Switch model number" }),
        on_off(#{ power_on_behavior: true }),
        commands_on_off(),
        local::local_action(#{ reporting: false }),
        commands_level_ctrl(),
        enum_lookup(#{ name: "switch_actions", lookup: [["off", 0], ["on", 1]], cluster: "genOnOffSwitchCfg", attribute: "switchActions", description: "Actions switch" }),
        enum_lookup(#{ name: "switch_type", lookup: [["toggle", 0], ["momentary", 1], ["multifunction", 2], ["brightness_level", 3]], cluster: "genOnOffSwitchCfg", attribute: "customSwitchType", description: "Switch type" }),
        enum_lookup(#{ name: "operation_mode", lookup: [["control_relay", 0], ["decoupled", 1]], cluster: "genOnOffSwitchCfg", attribute: "customRelayControl", reporting: #{ min: 0, max: 65000, change: 0 }, description: "Relay decoupled" }),
        numeric(#{ name: "min_level", access: "ALL", cluster: "genLevelCtrl", attribute: "minLevel", value_min: 1, value_max: 255, description: "Minimum level when decreasing" }),
        numeric(#{ name: "max_level", access: "ALL", cluster: "genLevelCtrl", attribute: "maxLevel", value_min: 1, value_max: 255, description: "Maximum level when increasing" }),
    ],
});
