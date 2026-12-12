// Woox R7067 — Thermostatic radiator valve
// Port of the zigbee-herdsman-converters definition (src/devices/woox.ts, "R7067").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_wnvhlcgl" },
    ],
    model: "R7067",
    vendor: "Woox",
    description: "Thermostatic radiator valve",

    exposes: [
        e::climate().with_local_temperature(access::STATE, "Current temperature measured on the device").with_setpoint("current_heating_setpoint", 0, 30, 0.5, access::STATE_SET).with_system_mode(["auto", "heat"], access::STATE_SET, "auto - Automatic mode. heat - Manual mode.").with_preset(["Comfort", "Eco"], "Mode of this device (similar to system_mode)"),
        e::away_mode(),
        e::numeric("comfort_temperature", access::STATE_SET).with_unit("°C").with_description("Comfort temperature").with_value_min(0).with_value_max(30),
        e::numeric("eco_temperature", access::STATE_SET).with_unit("°C").with_description("Eco temperature").with_value_min(0).with_value_max(35),
        e::numeric("local_temperature_calibration", access::STATE_SET).with_unit("°C").with_value_min(-5.5).with_value_max(5.5).with_value_step(0.1),
        e::child_lock(),
        e::binary("window_detection", access::STATE, "ON", "OFF"),
        e::numeric("window_detection_temperature", access::STATE_SET).with_unit("°C").with_value_min(0).with_value_max(30).with_value_step(0.5),
        e::numeric("window_detection_time", access::STATE_SET).with_unit("m").with_value_min(0).with_value_max(60).with_value_step(1),
        e::binary("boost_heating", access::STATE_SET, "ON", "OFF"),
        e::numeric("boost_time", access::STATE),
        e::numeric("error_status", access::STATE).with_description("Error status"),
        e::composite("programming_mode1", "holidays_schedule", 0).with_description("Schedule MODE ⏱ - In this mode, the device executes a preset holiday programming temperature time and temperature.").with_feature(e::text("holidays_schedule", access::STATE_SET)),
        e::composite("programming_mode2", "weekly_schedule", 0).with_description("Auto MODE ⏱ - In this mode, the device executes a preset week programming temperature time and temperature. ").with_feature(e::text("monday_schedule", access::STATE_SET)).with_feature(e::text("tuesday_schedule", access::STATE_SET)).with_feature(e::text("wednesday_schedule", access::STATE_SET)).with_feature(e::text("thursday_schedule", access::STATE_SET)).with_feature(e::text("friday_schedule", access::STATE_SET)).with_feature(e::text("saturday_schedule", access::STATE_SET)).with_feature(e::text("sunday_schedule", access::STATE_SET)),
    ],

    from_zigbee: [tuya::fz_woox_thermostat()],
    to_zigbee: [tuya::tz_woox_thermostat_child_lock(), tuya::tz_woox_thermostat_current_heating_setpoint(), tuya::tz_woox_thermostat_system_mode(), tuya::tz_woox_away_mode(), tuya::tz_woox_comfort_temperature(), tuya::tz_woox_eco_temperature(), tuya::tz_woox_local_temperature_calibration(), tuya::tz_woox_window_detection_temperature(), tuya::tz_woox_window_detection_time(), tuya::tz_woox_boost_heating(), tuya::tz_woox_schedule("holidays_schedule"), tuya::tz_woox_schedule("monday_schedule"), tuya::tz_woox_schedule("tuesday_schedule"), tuya::tz_woox_schedule("wednesday_schedule"), tuya::tz_woox_schedule("thursday_schedule"), tuya::tz_woox_schedule("friday_schedule"), tuya::tz_woox_schedule("saturday_schedule"), tuya::tz_woox_schedule("sunday_schedule")],

    extend: [
        tuya::base(#{ time_start: "2000" }),
    ],

    configure: [
        zcl::bind("genBasic", #{ endpoint: 1 }),
    ],
});
