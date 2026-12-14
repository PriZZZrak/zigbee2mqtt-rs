// Tuya TS0601_floor_thermostat_jrtvxwvy — Floor heating thermostat
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "TS0601_floor_thermostat_jrtvxwvy").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_jrtvxwvy" },
    ],
    model: "TS0601_floor_thermostat_jrtvxwvy",
    vendor: "Tuya",
    description: "Floor heating thermostat",

    exposes: [
        e::climate().with_system_mode(["off", "heat"], access::STATE_SET, "Mode of this device").with_setpoint("current_heating_setpoint", 5, 45, 0.5, access::STATE_SET).with_local_temperature(access::STATE, "Current temperature measured on the device").with_local_temperature_calibration(-9, 9, 1, access::STATE_SET).with_preset(["manual", "program"], "Mode of this device (similar to system_mode)").with_running_state(["idle", "heat"], access::STATE, "The current running state"),
        e::child_lock(),
        e::enum_("sensor", access::STATE_SET, ["internal", "external", "both"]).with_description("Temperature sensor used for control"),
    ],

    extend: [
        tuya::base(#{ time_start: "2000" }),
        tuya::datapoints([
            [1, "system_mode", #{ lookup: #{ "off": false, "heat": true } }],
            [2, "preset", #{ lookup: #{ "manual": tuya::enum_(0), "program": tuya::enum_(1) } }],
            [3, "running_state", #{ lookup: #{ "idle": tuya::enum_(0), "heat": tuya::enum_(1) } }],
            [16, "current_heating_setpoint", "divideBy10"],
            [24, "local_temperature", "divideBy10"],
            [27, "local_temperature_calibration", "raw"],
            [40, "child_lock", "lockUnlock"],
            [43, "sensor", #{ lookup: #{ "internal": tuya::enum_(0), "external": tuya::enum_(1), "both": tuya::enum_(2) } }],
        ]),
    ],
});
