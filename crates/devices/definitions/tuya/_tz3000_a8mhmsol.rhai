// Tuya _TZ3000_a8mhmsol — 2 gang switch module
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "_TZ3000_a8mhmsol").

device(#{
    fingerprint: [
        #{ model_id: "TS0002", manufacturer_name: "_TZ3000_a8mhmsol" },
    ],
    model: "_TZ3000_a8mhmsol",
    vendor: "Tuya",
    description: "2 gang switch module",
    endpoints: #{ l1: 1, l2: 2 },
    multi_endpoint: true,
    multi_endpoint_skip: ["power_on_behavior"],

    extend: [
        tuya::base(),
        tuya::on_off(#{ switch_type: true, backlight_mode_off_on: true, indicator_mode: true, on_off_countdown: true, inching_switch: true, endpoints: ["l1", "l2"] }),
        custom_cluster("manuSpecificTuya4", 57344, #{ "random_timing": #{ id: 53249, type: 66 }, "cycle_timing": #{ id: 53250, type: 66 }, "inching": #{ id: 53251, type: 66 } }, #{ commands: #{ "setRandomTiming": #{ id: 247, parameters: [#{ "name": "payload", "type": 1008 }] }, "setCycleTiming": #{ id: 248, parameters: [#{ "name": "payload", "type": 1008 }] }, "setInchingSwitch": #{ id: 251, parameters: [#{ "name": "payload", "type": 1008 }] } } }),
    ],

    configure: [
        zcl::optional(zcl::read("genBasic", ["manufacturerName", "zclVersion", "appVersion", "modelId", "powerSource", 0xfffe])),
        zcl::bind("genOnOff", #{ endpoint: 1 }),
        zcl::bind("genOnOff", #{ endpoint: 2 }),
    ],
});
