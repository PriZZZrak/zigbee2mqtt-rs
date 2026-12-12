// Tuya X5H-GB-B — Wall-mount thermostat
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "X5H-GB-B").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_2ekuz3dz" },
    ],
    model: "X5H-GB-B",
    vendor: "Tuya",
    description: "Wall-mount thermostat",
    white_label: [
        #{ vendor: "Beok", model: "TGR85-ZB" },
        #{ vendor: "AVATTO", model: "ZWT-100-16A" },
    ],

    exposes: [
        e::climate().with_setpoint("current_heating_setpoint", 5, 60, 0.5, access::STATE_SET).with_local_temperature(access::STATE, "Current temperature measured on the device").with_local_temperature_calibration(-9.9, 9.9, 0.1, access::STATE_SET).with_system_mode(["off", "heat"], access::STATE_SET, "Mode of this device").with_running_state(["idle", "heat"], access::STATE, "The current running state").with_preset(["manual", "program"], "Mode of this device (similar to system_mode)"),
        e::enum_("sensor", access::STATE_SET, ["internal", "external", "both"]).with_description("Select temperature sensor to use").with_category("config"),
        e::text("schedule", access::STATE_SET).with_description("There are 8 periods in the schedule in total. 6 for workdays and 2 for holidays. It should be set in the following format for each of the periods: `hours:minutes/temperature`. All periods should be set at once and delimited by the space symbol. For example: `06:00/20.5 08:00/15 11:30/15 13:30/15 17:00/22 22:00/15 06:00/20 22:00/15`. The thermostat doesn't report the schedule by itself even if you change it manually from device"),
        e::child_lock(),
        e::enum_("week", access::STATE_SET, ["5+2", "6+1", "7"]).with_description("Week format user for schedule"),
        e::enum_("brightness_state", access::STATE_SET, ["off", "low", "medium", "high"]).with_description("Screen brightness"),
        e::binary("sound", access::STATE_SET, "ON", "OFF").with_description("Switches beep sound when interacting with thermostat"),
        e::binary("frost_protection", access::STATE_SET, "ON", "OFF").with_description("Antifreeze function"),
        e::binary("factory_reset", access::STATE_SET, "ON", "OFF").with_description("Resets all settings to default. Doesn't unpair device."),
        e::numeric("heating_temp_limit", access::STATE_SET).with_unit("°C").with_description("Heating temperature limit").with_value_min(5).with_value_max(60).with_value_step(1).with_preset("default", 35, "Default value"),
        e::numeric("deadzone_temperature", access::STATE_SET).with_unit("°C").with_description("The delta between local_temperature and current_heating_setpoint to trigger Heat").with_value_min(0.5).with_value_max(9.5).with_value_step(0.5).with_preset("default", 1, "Default value"),
        e::numeric("upper_temp", access::STATE_SET).with_unit("°C").with_value_min(35).with_value_max(95).with_value_step(1).with_preset("default", 60, "Default value"),
    ],

    from_zigbee: [tuya::fz_x5h_thermostat()],
    to_zigbee: [tuya::tz_x5h_thermostat()],

    extend: [
        tuya::base(#{ time_start: "2000" }),
    ],
});
