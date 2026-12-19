// Slacky-DIY THERM_SLACKY_DIY_R01 — Tuya Thermostat for Floor Heating with custom Firmware
// Port of the zigbee-herdsman-converters definition (src/devices/slacky_diy.ts, "THERM_SLACKY_DIY_R01").

import "thermostat";

device(#{
    zigbee_model: ["Tuya_Thermostat_r01"],
    model: "THERM_SLACKY_DIY_R01",
    vendor: "Slacky-DIY",
    description: "Tuya Thermostat for Floor Heating with custom Firmware",
    ota: true,
    endpoints: #{ day: 1, night: 2 },

    exposes: [
        e::child_lock().with_access(access::ALL),
        e::enum_("programming_operation_mode", access::ALL, ["setpoint", "schedule"]).with_description("Setpoint or Schedule mode"),
        e::enum_("sensor", access::ALL, ["Inner (IN)", "All (AL)", "Outer (OU)"]).with_description("Select temperature sensor to use"),
        e::numeric("deadzone_temperature", access::ALL).with_unit("°C").with_description("The delta between local_temperature and current_heating_setpoint to trigger activity").with_value_min(1).with_value_max(5).with_value_step(1),
        e::numeric("max_heat_setpoint_limit", access::ALL).with_unit("°C").with_description("Maximum Heating set point limit").with_value_min(15).with_value_max(45).with_value_step(1),
        e::climate().with_local_temperature(access::STATE_GET, "Current temperature measured on the device").with_setpoint("occupied_heating_setpoint", 5, 45, 1, access::ALL).with_local_temperature_calibration(-9, 9, 1, access::ALL).with_system_mode(["off", "heat"], access::ALL, "Mode of this device").with_running_state(["idle", "heat"], access::STATE, "The current running state").with_weekly_schedule(["heat"]),
        e::text("schedule_monday", access::STATE).with_description("Schedule for the working week"),
        e::text("schedule_saturday", access::STATE).with_description("Saturday's schedule"),
        e::text("schedule_sunday", access::STATE).with_description("Sunday's schedule"),
    ],

    from_zigbee: thermostat::from_zigbee("R01"),
    to_zigbee: thermostat::to_zigbee("R01"),
    extend: [thermostat::cluster()],
    configure: thermostat::configure("R01"),
});
