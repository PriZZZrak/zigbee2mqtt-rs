// Atlantic Group 100050768800 — Divali Neo connected radiator vertical with light
// Port of the zigbee-herdsman-converters definition (src/devices/atlantic.ts, "100050768800").

device(#{
    zigbee_model: ["100050768800"],
    model: "100050768800",
    vendor: "Atlantic Group",
    description: "Divali Neo connected radiator vertical with light",

    extend: [
        device_endpoints(#{ endpoints: [["1", 1], ["230", 230], ["232", 232], ["233", 233]], multi_endpoint_skip: ["local_temperature", "occupied_heating_setpoint", "system_mode", "running_mode", "control_sequence_of_operation", "abs_min_heat_setpoint_limit", "abs_max_heat_setpoint_limit", "min_heat_setpoint_limit", "max_heat_setpoint_limit", "temperature_setpoint_hold", "temperature_setpoint_hold_duration", "programming_operation_mode", "keypad_lockout", "temperature_display_mode", "occupancy", "power", "energy"] }),
        identify(),
        thermostat(#{ local_temperature: #{  }, setpoints: #{ values: #{ "occupiedHeatingSetpoint": #{ "min": 7, "max": 30, "step": 0.5 } } }, system_mode: #{ values: ["off", "heat"] } }),
        occupancy(),
        electricity_meter(#{ cluster: "metering", power: false, energy: #{ multiplier: 1, divisor: 1000, max: "1_HOUR" } }),
        light(#{ endpoint_names: ["233"] }),
    ],
});
