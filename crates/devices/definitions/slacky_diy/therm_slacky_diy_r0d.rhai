// Slacky-DIY THERM_SLACKY_DIY_R0D — Tuya Thermostat for Floor Heating with custom Firmware
// Port of the zigbee-herdsman-converters definition (src/devices/slacky_diy.ts, "THERM_SLACKY_DIY_R0D").

import "thermostat";

device(#{
    zigbee_model: ["Tuya_Thermostat_r0D"],
    model: "THERM_SLACKY_DIY_R0D",
    vendor: "Slacky-DIY",
    description: "Tuya Thermostat for Floor Heating with custom Firmware",
    ota: true,
    endpoints: #{ day: 1, night: 2 },

    exposes: [
        e::child_lock().with_access(access::ALL),
        e::enum_("brightness_level", access::ALL, ["Off", "Low", "Medium", "High"]).with_description("Screen idle brightness"),
        e::enum_("screen_sleep_time", access::ALL, ["10s", "20s", "30s", "40s", "50s", "60s"]).with_description("Screen sleep timeout"),
        e::binary("led_indicator", access::ALL, "On", "Off").with_description("Enables/disables light ring indicator"),
        e::enum_("programming_operation_mode", access::ALL, ["setpoint", "schedule", "schedule_with_preheat", "eco"]).with_description("Setpoint or Schedule mode"),
        e::numeric("hysteresis_temperature", access::ALL).with_unit("°C").with_description("The delta between local_temperature and current_heating_setpoint to trigger activity").with_value_min(0.5).with_value_max(5).with_value_step(0.5),
        e::numeric("min_heat_setpoint_limit", access::ALL).with_unit("°C").with_description("Minimum Heating set point limit").with_value_min(5).with_value_max(15).with_value_step(1),
        e::numeric("max_heat_setpoint_limit", access::ALL).with_unit("°C").with_description("Maximum Heating set point limit").with_value_min(35).with_value_max(45).with_value_step(1),
        e::numeric("frost_protect", access::ALL).with_unit("°C").with_description("Protection against minimum freezing temperature").with_value_min(0).with_value_max(10).with_value_step(1),
        e::numeric("heat_protect", access::ALL).with_unit("°C").with_description("Protection against maximum heating temperature").with_value_min(10).with_value_max(70).with_value_step(1),
        e::numeric("eco_mode_cool_temperature", access::ALL).with_unit("°C").with_description("Set cool temperature in eco mode").with_value_min(10).with_value_max(30).with_value_step(1),
        e::enum_("sensor", access::ALL, ["Inner (IN)", "All (AL)", "Outer (OU)"]).with_description("Select temperature sensor to use"),
        e::numeric("outdoor_temperature", access::STATE_GET).with_unit("°C").with_description("Current temperature measured from the floor outer sensor"),
        e::climate().with_local_temperature(access::STATE_GET, "Current temperature measured on the device").with_setpoint("occupied_heating_setpoint", 5, 45, 1, access::ALL).with_local_temperature_calibration(-10, 10, 1, access::ALL).with_system_mode(["off", "heat"], access::ALL, "Mode of this device").with_running_state(["idle", "heat"], access::STATE, "The current running state").with_weekly_schedule(["heat"]),
        e::text("schedule_monday", access::STATE).with_description("Monday's schedule"),
        e::text("schedule_tuesday", access::STATE).with_description("Tuesday's schedule"),
        e::text("schedule_wednesday", access::STATE).with_description("Wednesday's schedule"),
        e::text("schedule_thursday", access::STATE).with_description("Thursday's schedule"),
        e::text("schedule_friday", access::STATE).with_description("Friday's schedule"),
        e::text("schedule_saturday", access::STATE).with_description("Saturday's schedule"),
        e::text("schedule_sunday", access::STATE).with_description("Sunday's schedule"),
        e::enum_("settings_reset", access::SET, ["Default"]).with_description("Default settings"),
    ],

    from_zigbee: thermostat::from_zigbee("R0D"),
    to_zigbee: thermostat::to_zigbee("R0D"),
    extend: [thermostat::cluster()],
    configure: thermostat::configure("R0D"),
});
