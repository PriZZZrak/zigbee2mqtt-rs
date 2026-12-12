// Tuya D3-DPWK-TY — HVAC controller
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "D3-DPWK-TY").

device(#{
    zigbee_model: ["6dfgetq"],
    model: "D3-DPWK-TY",
    vendor: "Tuya",
    description: "HVAC controller",

    exposes: [
        e::climate().with_setpoint("current_heating_setpoint", 5, 30, 0.5, access::STATE_SET).with_local_temperature(access::STATE, "Current temperature measured on the device").with_system_mode(["off", "auto", "heat"], access::STATE_SET, "Mode of this device").with_running_state(["idle", "heat", "cool"], access::STATE, "The current running state"),
    ],

    from_zigbee: [tuya::fz_tuya_thermostat(#{ "presets": #{ "0": "away", "1": "schedule", "2": "manual", "3": "comfort", "4": "eco", "5": "boost", "6": "complex" } }), tuya::fz_tuya_dimmer()],
    to_zigbee: [tuya::tz_tuya_thermostat_current_heating_setpoint(), tuya::tz_tuya_thermostat_system_mode(#{ "system_modes": #{ "0": "auto", "1": "cool", "2": "heat", "3": "dry", "4": "fan" } }), tuya::tz_tuya_thermostat_fan_mode(), tuya::tz_tuya_dimmer_state()],
});
