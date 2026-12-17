// SONOFF SNZB-02B — Temperature and humidity sensor
// Port of the zigbee-herdsman-converters definition (src/devices/sonoff.ts).

device(#{
    zigbee_model: ["SNZB-02B", "SNZT-02B"],
    model: "SNZB-02B",
    vendor: "SONOFF",
    description: "Temperature and humidity sensor",
    white_label: [#{ model: "SNZT-02B", vendor: "SONOFF", fingerprint: [#{ model_id: "SNZT-02B" }] }],
    ota: true,
    extend: [
        custom_cluster("customClusterEwelink", 0xfc11, #{
            temperatureCalibration: #{ id: 0x2003, type: "int16", write: true },
            humidityCalibration: #{ id: 0x2004, type: "int16", write: true },
        }),
        // official cluster
        battery(),
        temperature(#{ reporting: #{ min: 5, max: 3600, change: 20 } }),
        humidity(#{ value_min: 0, value_max: 100, reporting: #{ min: 5, max: 3600, change: 100 } }),
        sonoff::temperature_humidity_calculated_values(),
        bind_cluster("genPollCtrl"),
        // attributes
        numeric(#{
            name: "temperature_calibration",
            cluster: "customClusterEwelink",
            attribute: "temperatureCalibration",
            entity_category: "config",
            description: "Offset to add/subtract to the reported temperature. Note: wake up the device by pressing the button on the top before changing this value.",
            value_min: -50,
            value_max: 50,
            scale: 100,
            value_step: 0.1,
            unit: "°C",
        }),
        numeric(#{
            name: "humidity_calibration",
            cluster: "customClusterEwelink",
            attribute: "humidityCalibration",
            entity_category: "config",
            description: "Offset to add/subtract to the reported relative humidity. Note: wake up the device by pressing the button on the top before changing this value.",
            value_min: -50,
            value_max: 50,
            scale: 100,
            value_step: 0.1,
            unit: "%",
        }),
    ],
});
