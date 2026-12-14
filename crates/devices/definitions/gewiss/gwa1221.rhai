// Gewiss GWA1221 — Chorus axial dimmer module
// Port of the zigbee-herdsman-converters definition (src/devices/gewiss.ts, "GWA1221").

device(#{
    zigbee_model: ["GWA1221_DIMMER"],
    model: "GWA1221",
    vendor: "Gewiss",
    description: "Chorus axial dimmer module",

    extend: [
        numeric(#{ name: "device_temperature", cluster: "genDeviceTempCfg", attribute: "currentTemperature", reporting: false, description: "Temperature of the device", unit: "°C", access: "STATE_GET", entity_category: "diagnostic" }),
        identify(),
        light(#{ configure_reporting: true, effect: false }),
        lighting_ballast(),
        electricity_meter(#{ cluster: "electrical", electrical_measurement_type: "ac", power: false, voltage: false, current: #{ divisor: 1000, multiplier: 1, change: 5 } }),
        custom_cluster("gewissLed", 64889, #{ "ledStandby": #{ id: 1, type: 32 }, "ledMovimento": #{ id: 3, type: 32 } }, #{ manufacturer_code: 6548 }),
        numeric(#{ name: "led_standby_brightness", cluster: "gewissLed", attribute: #{ id: 1, type: 32 }, description: "LED brightness when load is off", value_min: 0, value_max: 100, value_step: 1, unit: "%", scale: 2.55, entity_category: "config", access: "ALL", manufacturer_code: 6548 }),
        numeric(#{ name: "led_moving_brightness", cluster: "gewissLed", attribute: #{ id: 3, type: 32 }, description: "LED brightness when load is on", value_min: 0, value_max: 100, value_step: 1, unit: "%", scale: 2.55, entity_category: "config", access: "ALL", manufacturer_code: 6548 }),
    ],
});
