// Schneider Electric NH3516A — Rotary dimmer
// Port of the zigbee-herdsman-converters definition (src/devices/schneider_electric.ts, "NH3516A").

import "local";

device(#{
    zigbee_model: ["NHROTARY/UNIDIM/1"],
    model: "NH3516A",
    vendor: "Schneider Electric",
    description: "Rotary dimmer",
    white_label: [
        #{ vendor: "ELKO", model: "EKO07278" },
        #{ vendor: "ELKO", model: "EKO07279" },
        #{ vendor: "ELKO", model: "EKO07280" },
        #{ vendor: "ELKO", model: "EKO07281" },
        #{ vendor: "ELKO", model: "EKO30198" },
        #{ vendor: "Schneider", model: "WDE002961" },
        #{ vendor: "Schneider", model: "WDE003961" },
        #{ vendor: "Schneider", model: "WDE004961" },
    ],
    ota: true,

    extend: [
        light(#{ effect: false, power_on_behavior: false, color: false, configure_reporting: true, level_config: #{ features: ["on_level", "current_level_startup"] } }),
        lighting_ballast(),
        custom_cluster("lightingBallastCfg", 769, #{ "wiserControlMode": #{ id: 57344, type: 48, manufacturer_code: 4190, max: 255, write: true } }),
        local::dimming_mode(),
        device_endpoints(#{ endpoints: [["default", 3], ["indicator", 21]], multi_endpoint_skip: ["state", "brightness", "level_config"] }),
        custom_cluster("manuSpecificSchneiderLightSwitchConfiguration", 65303, #{ "ledIndication": #{ id: 0, type: 48, write: true, max: 255 }, "upSceneID": #{ id: 16, type: 32, write: true, max: 255 }, "upGroupID": #{ id: 17, type: 33, write: true, max: 65535 }, "downSceneID": #{ id: 32, type: 32, max: 255, write: true }, "downGroupID": #{ id: 33, type: 33, max: 65535, write: true }, "switchActions": #{ id: 1, type: 48, write: true, max: 255 } }, #{ manufacturer_code: 4190 }),
        enum_lookup(#{ name: "indicator_mode", lookup: [["reverse_with_load", 2], ["consistent_with_load", 0], ["always_off", 3], ["always_on", 1]], cluster: "manuSpecificSchneiderLightSwitchConfiguration", attribute: "ledIndication", description: "Set Indicator Mode for indicator switch.", endpoint_name: "indicator" }),
    ],
});
