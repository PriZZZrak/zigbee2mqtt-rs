// Tuya L2-T-F-MF — Smart Zigbee fan coil thermostat
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "L2-T-F-MF").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_4vbj3fxh" },
    ],
    model: "L2-T-F-MF",
    vendor: "Tuya",
    description: "Smart Zigbee fan coil thermostat",

    exposes: [
        e::climate().with_local_temperature(access::STATE, "Current temperature measured on the device").with_system_mode(["off", "cool", "heat", "fan_only"], access::STATE_SET, "Mode of this device").with_fan_mode(["low", "medium", "high", "auto"], access::STATE_SET, "Mode of the fan").with_setpoint("current_heating_setpoint", 5, 45, 0.5, access::STATE_SET),
        e::numeric("local_temperature_calibration", access::STATE_SET).with_unit("°C").with_description("Temperature compensation setting").with_value_min(-9).with_value_max(9).with_value_step(1),
        e::numeric("screen_brightness", access::STATE_SET).with_description("Display brightness level").with_value_min(1).with_value_max(9).with_value_step(1),
        e::numeric("deadzone_temperature", access::STATE_SET).with_unit("°C").with_description("Temperature deadzone").with_value_min(0.5).with_value_max(5).with_value_step(0.5),
        e::numeric("min_temperature_limit", access::STATE_SET).with_unit("°C").with_description("Minimum temperature limit").with_value_min(5).with_value_max(15).with_value_step(1),
        e::numeric("max_temperature_limit", access::STATE_SET).with_unit("°C").with_description("Maximun temperature limit").with_value_min(16).with_value_max(45).with_value_step(1),
        e::enum_("child_lock", access::STATE_SET, ["locked", "unlocked"]).with_description("Child lock"),
        e::numeric("eco_temperature_heating", access::STATE_SET).with_unit("°C").with_description("Eco heating temperature").with_value_min(20).with_value_max(30).with_value_step(1),
        e::numeric("eco_temperature_cooling", access::STATE_SET).with_unit("°C").with_description("Eco cooling temperature").with_value_min(20).with_value_max(30).with_value_step(1),
    ],

    extend: [
        tuya::base(#{ time_start: "1970" }),
        tuya::datapoints([
            // the power: only `system_mode` shows it, `state` is null
            [1, "state", #{ from: |v, meta| {
                let mode = meta.state.system_mode_device;
                if mode == () { mode = "fan_only"; }
                tuya::with_state((), #{ system_mode: if v == true { mode } else { "off" }, state: () })
            } }],
            [2, "system_mode", #{ powered_mode: ["cool", "heat", "fan_only"] }],
            [16, "local_temperature", "divideBy10"],
            [18, "min_temperature_limit", "divideBy10"],
            [34, "max_temperature_limit", "divideBy10"],
            [39, "child_lock", #{ lookup: #{ "unlocked": false, "locked": true } }],
            [49, "fan_mode", #{ lookup: #{ "auto": tuya::enum_(0), "high": tuya::enum_(1), "medium": tuya::enum_(2), "low": tuya::enum_(3) } }],
            [50, "current_heating_setpoint", "divideBy10"],
            [101, "screen_brightness", "raw"],
            [102, "local_temperature_calibration", "raw"],
            [104, "deadzone_temperature", "divideBy10"],
            [107, "eco_temperature_heating", "raw"],
            [109, "eco_temperature_cooling", "raw"],
        ]),
    ],
});
