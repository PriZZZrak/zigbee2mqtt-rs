// Slacky-DIY THERM_SLACKY_DIY_R09 — Tuya Thermostat for Floor Heating with custom Firmware
// Port of the zigbee-herdsman-converters definition (src/devices/slacky_diy.ts, "THERM_SLACKY_DIY_R09").

import "thermostat";

device(#{
    zigbee_model: ["Tuya_Thermostat_r09"],
    model: "THERM_SLACKY_DIY_R09",
    vendor: "Slacky-DIY",
    description: "Tuya Thermostat for Floor Heating with custom Firmware",
    ota: true,
    endpoints: #{ day: 1, night: 2 },

    exposes: [
        e::child_lock().with_access(access::ALL),
        e::binary("mode_child_lock", access::ALL, "partial", "all").with_description("Child lock mode - all/partial"),
        e::binary("relay_type", access::ALL, "NC", "NO").with_description("Relay type NC/NO"),
        e::enum_("programming_operation_mode", access::ALL, ["setpoint", "schedule"]).with_description("Setpoint or Schedule mode"),
        e::enum_("sensor", access::ALL, ["Inner (IN)", "All (AL)", "Outer (OU)"]).with_description("Select temperature sensor to use"),
        e::numeric("hysteresis_temperature", access::ALL).with_unit("°C").with_description("The delta between local_temperature and current_heating_setpoint to trigger activity").with_value_min(1).with_value_max(5).with_value_step(0.5),
        e::numeric("min_heat_setpoint_limit", access::ALL).with_unit("°C").with_description("Minimum Heating set point limit").with_value_min(5).with_value_max(15).with_value_step(1),
        e::numeric("max_heat_setpoint_limit", access::ALL).with_unit("°C").with_description("Maximum Heating set point limit").with_value_min(15).with_value_max(45).with_value_step(1),
        e::numeric("frost_protect", access::ALL).with_unit("°C").with_description("Protection against minimum freezing temperature").with_value_min(0).with_value_max(10).with_value_step(1),
        e::numeric("heat_protect", access::ALL).with_unit("°C").with_description("Protection against maximum heating temperature").with_value_min(25).with_value_max(70).with_value_step(1),
        e::numeric("brightness", access::ALL).with_description("Screen brightness 06:00 - 22:00").with_value_min(0).with_value_max(8).with_endpoint("day"),
        e::numeric("brightness", access::ALL).with_description("Screen brightness 22:00 - 06:00").with_value_min(0).with_value_max(8).with_endpoint("night"),
        e::binary("eco_mode", access::ALL, "On", "Off").with_description("On/Off Sleep Mode"),
        e::numeric("eco_mode_heat_temperature", access::ALL).with_unit("°C").with_description("Set heat temperature in eco mode").with_value_min(5).with_value_max(45).with_value_step(1),
        e::numeric("external_temperature_calibration", access::ALL).with_unit("°C").with_description("External temperature calibration").with_value_min(-9).with_value_max(9).with_value_step(1),
        e::numeric("outdoor_temperature", access::STATE_GET).with_unit("°C").with_description("Current temperature measured from the floor outer sensor"),
        e::climate().with_local_temperature(access::STATE_GET, "Current temperature measured on the device").with_setpoint("occupied_heating_setpoint", 5, 45, 0.5, access::ALL).with_local_temperature_calibration(-9, 9, 1, access::ALL).with_system_mode(["off", "heat"], access::ALL, "Mode of this device").with_running_state(["idle", "heat"], access::STATE, "The current running state").with_weekly_schedule(["heat"]),
        e::text("schedule_monday", access::STATE).with_description("Monday's schedule"),
        e::text("schedule_tuesday", access::STATE).with_description("Tuesday's schedule"),
        e::text("schedule_wednesday", access::STATE).with_description("Wednesday's schedule"),
        e::text("schedule_thursday", access::STATE).with_description("Thursday's schedule"),
        e::text("schedule_friday", access::STATE).with_description("Friday's schedule"),
        e::text("schedule_saturday", access::STATE).with_description("Saturday's schedule"),
        e::text("schedule_sunday", access::STATE).with_description("Sunday's schedule"),
        e::enum_("settings_reset", access::SET, ["Default"]).with_description("Default settings"),
    ],

    from_zigbee: thermostat::from_zigbee("R09"),
    to_zigbee: thermostat::to_zigbee("R09"),
    extend: [thermostat::cluster()],
    configure: thermostat::configure("R09"),
});
