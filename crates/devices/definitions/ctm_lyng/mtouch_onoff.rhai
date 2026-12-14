// CTM Lyng mTouch_OnOff — mTouch OnOff 2P OP, touch switch with timer
// Port of the zigbee-herdsman-converters definition (src/devices/ctm.ts, "mTouch_OnOff").

device(#{
    zigbee_model: ["mTouch OnOff"],
    model: "mTouch_OnOff",
    vendor: "CTM Lyng",
    description: "mTouch OnOff 2P OP, touch switch with timer",
    ota: true,

    extend: [
        device_endpoints(#{ endpoints: [["1", 1], ["2", 2]], multi_endpoint_skip: ["state", "on", "off", "power_on_behavior"] }),
        numeric(#{ name: "device_temperature", cluster: "genDeviceTempCfg", attribute: "currentTemperature", reporting: false, description: "Temperature of the device", unit: "°C", access: "STATE_GET", entity_category: "diagnostic" }),
        identify(),
        on_off(),
        binary(#{ name: "timer_active", cluster: "msOccupancySensing", attribute: "occupancy", value_on: [true, 1], value_off: [false, 0], description: "Indicates whether the timer is running (HEX switch in position 1-E)", access: "STATE_GET", reporting: #{ min: 0, max: "1_HOUR", change: 1 } }),
        numeric(#{ name: "timer_remaining", cluster: "genOnOff", attribute: "onTime", unit: "s", scale: 10, precision: 0, access: "STATE_GET", description: "Time left before the timer switches the load off" }),
        commands_on_off(#{ endpoint_names: ["2"] }),
    ],
});
