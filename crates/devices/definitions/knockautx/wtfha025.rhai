// KnockautX WTFHA025 — Wall thermostat for underfloor heating
// Port of the zigbee-herdsman-converters definition (src/devices/knockautx.ts, "WTFHA025").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_kafooqvr" },
    ],
    model: "WTFHA025",
    vendor: "KnockautX",
    description: "Wall thermostat for underfloor heating",

    exposes: [
        e::climate().with_setpoint("current_heating_setpoint", 5, 35, 0.5, access::STATE_SET).with_local_temperature(access::STATE, "Current temperature measured on the device").with_system_mode(["heat", "auto"], access::STATE_SET, "Mode of this device").with_local_temperature_calibration(-9, 9, 1, access::STATE_SET),
        e::numeric("deadzone_temperature", access::STATE_SET).with_unit("°C").with_description("The delta between local_temperature and current_heating_setpoint to trigger Heat").with_value_min(0.5).with_value_max(2.5).with_value_step(0.5),
        e::numeric("auto_heating_setpoint", access::STATE_SET).with_unit("°C").with_description("Target temperature for auto / schedule mode").with_value_min(5).with_value_max(35).with_value_step(0.5),
    ],

    extend: [
        tuya::base(#{ time_start: "1970" }),
        tuya::datapoints([
            [109, "local_temperature_calibration", "divideBy10"],
            [110, "deadzone_temperature", "divideBy10"],
            [123, "auto_heating_setpoint", "divideBy10"],
            [126, "current_heating_setpoint", "divideBy10"],
            [127, "local_temperature", "divideBy10"],
            [128, "system_mode", #{ lookup: #{ "heat": tuya::enum_(0), "auto": tuya::enum_(1) } }],
        ]),
    ],
});
