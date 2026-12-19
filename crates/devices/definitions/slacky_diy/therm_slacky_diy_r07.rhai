// Slacky-DIY THERM_SLACKY_DIY_R07 — Tuya Thermostat for Floor Heating with custom Firmware
// Port of the zigbee-herdsman-converters definition (src/devices/slacky_diy.ts, "THERM_SLACKY_DIY_R07").

import "thermostat";

device(#{
    zigbee_model: ["Tuya_Thermostat_r07"],
    model: "THERM_SLACKY_DIY_R07",
    vendor: "Slacky-DIY",
    description: "Tuya Thermostat for Floor Heating with custom Firmware",
    ota: true,
    endpoints: #{ day: 1, night: 2 },

    exposes: [
        e::child_lock().with_access(access::ALL),
        e::enum_("programming_operation_mode", access::ALL, ["setpoint", "schedule"]).with_description("Setpoint or Schedule mode"),
        e::numeric("deadzone_temperature", access::ALL).with_unit("°C").with_description("The delta between local_temperature and current_heating_setpoint to trigger activity").with_value_min(1).with_value_max(5).with_value_step(1),
        e::numeric("min_heat_setpoint_limit", access::ALL).with_unit("°C").with_description("Minimum Heating set point limit").with_value_min(5).with_value_max(15).with_value_step(1),
        e::numeric("max_heat_setpoint_limit", access::ALL).with_unit("°C").with_description("Maximum Heating set point limit").with_value_min(15).with_value_max(45).with_value_step(1),
        e::binary("eco_mode", access::ALL, "On", "Off").with_description("On/Off Eco Mode"),
        e::numeric("eco_mode_cool_temperature", access::ALL).with_unit("°C").with_description("Set cool temperature in eco mode").with_value_min(10).with_value_max(30).with_value_step(1),
        e::numeric("eco_mode_heat_temperature", access::ALL).with_unit("°C").with_description("Set heat temperature in eco mode").with_value_min(10).with_value_max(30).with_value_step(1),
        e::binary("fan_control", access::ALL, "On", "Off").with_description("On/Off Fan Control"),
        e::climate().with_local_temperature(access::STATE_GET, "Current temperature measured on the device").with_setpoint("occupied_heating_setpoint", 5, 45, 0.5, access::ALL).with_local_temperature_calibration(-9, 9, 1, access::ALL).with_system_mode(["off", "heat", "cool", "fan_only"], access::ALL, "Mode of this device").with_running_state(["idle", "heat", "cool", "fan_only"], access::STATE, "The current running state").with_fan_mode(["low", "medium", "high", "auto"], access::ALL, "Mode of the fan").with_weekly_schedule(["cool"]),
        e::text("schedule_monday", access::STATE).with_description("Monday's schedule"),
        e::text("schedule_tuesday", access::STATE).with_description("Tuesday's schedule"),
        e::text("schedule_wednesday", access::STATE).with_description("Wednesday's schedule"),
        e::text("schedule_thursday", access::STATE).with_description("Thursday's schedule"),
        e::text("schedule_friday", access::STATE).with_description("Friday's schedule"),
        e::text("schedule_saturday", access::STATE).with_description("Saturday's schedule"),
        e::text("schedule_sunday", access::STATE).with_description("Sunday's schedule"),
    ],

    from_zigbee: thermostat::from_zigbee("R07"),
    to_zigbee: thermostat::to_zigbee("R07"),
    extend: [thermostat::cluster()],
    configure: thermostat::configure("R07"),
});
