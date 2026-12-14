// ENGO EREL-16ZB — Smart relay 1x16A
// Port of the zigbee-herdsman-converters definition (src/devices/engo.ts, "EREL-16ZB").

device(#{
    fingerprint: [
        #{ model_id: "TS0002", manufacturer_name: "_TZ3218_sfjr4fnz" },
    ],
    model: "EREL-16ZB",
    vendor: "ENGO",
    description: "Smart relay 1x16A",

    extend: [
        tuya::base(),
        tuya::on_off(#{ switch_type: true, power_on_behavior2: true, indicator_mode: true, on_off_countdown: true }),
        custom_cluster("manuSpecificTuya4", 57344, #{ "random_timing": #{ id: 53249, type: 66 }, "cycle_timing": #{ id: 53250, type: 66 }, "inching": #{ id: 53251, type: 66 } }, #{ commands: #{ "setRandomTiming": #{ id: 247, parameters: [#{ "name": "payload", "type": 1008 }] }, "setCycleTiming": #{ id: 248, parameters: [#{ "name": "payload", "type": 1008 }] }, "setInchingSwitch": #{ id: 251, parameters: [#{ "name": "payload", "type": 1008 }] } } }),
    ],

    configure: [
        zcl::optional(zcl::read("genBasic", ["manufacturerName", "zclVersion", "appVersion", "modelId", "powerSource", 0xfffe])),
        zcl::bind("genOnOff", #{ endpoint: 1 }),
    ],
});
