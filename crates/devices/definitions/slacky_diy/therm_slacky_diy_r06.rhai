// Slacky-DIY THERM_SLACKY_DIY_R06 — Tuya Thermostat for Floor Heating with custom Firmware
// Port of the zigbee-herdsman-converters definition (src/devices/slacky_diy.ts, "THERM_SLACKY_DIY_R06").

import "thermostat";

device(#{
    zigbee_model: ["Tuya_Thermostat_r06"],
    model: "THERM_SLACKY_DIY_R06",
    vendor: "Slacky-DIY",
    description: "Tuya Thermostat for Floor Heating with custom Firmware",
    ota: true,
    endpoints: #{ day: 1, night: 2 },

    exposes: [
        e::child_lock().with_access(access::ALL),
        e::binary("sound", access::ALL, "On", "Off").with_description("Sound On/Off"),
        e::binary("relay_type", access::ALL, "NC", "NO").with_description("Relay type NC/NO"),
        e::enum_("brightness_level", access::ALL, ["Off", "Low", "Medium", "High"]).with_description("Screen brightness"),
        e::enum_("programming_operation_mode", access::ALL, ["setpoint", "schedule"]).with_description("Setpoint or Schedule mode"),
        e::enum_("sensor", access::ALL, ["Inner (IN)", "All (AL)", "Outer (OU)"]).with_description("Select temperature sensor to use"),
        e::numeric("hysteresis_temperature", access::ALL).with_unit("°C").with_description("The delta between local_temperature and current_heating_setpoint to trigger activity").with_value_min(0.5).with_value_max(10).with_value_step(0.5),
        e::numeric("max_heat_setpoint_limit", access::ALL).with_unit("°C").with_description("Maximum Heating set point limit").with_value_min(15).with_value_max(95).with_value_step(1),
        e::binary("frost_protect_on_off", access::ALL, "On", "Off").with_description("Frost protection"),
        e::numeric("heat_protect", access::ALL).with_unit("°C").with_description("Protection against maximum heating temperature").with_value_min(35).with_value_max(60).with_value_step(1),
        e::climate().with_local_temperature(access::STATE_GET, "Current temperature measured on the device").with_setpoint("occupied_heating_setpoint", 5, 45, 0.5, access::ALL).with_local_temperature_calibration(-9.9, 9.9, 0.1, access::ALL).with_system_mode(["off", "heat"], access::ALL, "Mode of this device").with_running_state(["idle", "heat"], access::STATE, "The current running state").with_weekly_schedule(["heat"]),
        e::text("schedule_monday", access::STATE).with_description("Schedule for the working week"),
        e::text("schedule_sunday", access::STATE).with_description("Weekend schedule"),
        e::enum_("schedule_mode", access::ALL, ["Off", "5+2", "6+1", "7"]).with_description("Schedule mode"),
        e::enum_("settings_reset", access::SET, ["Default"]).with_description("Default settings"),
    ],

    from_zigbee: thermostat::from_zigbee("R06"),
    to_zigbee: thermostat::to_zigbee("R06"),
    extend: [thermostat::cluster()],
    configure: thermostat::configure("R06"),
});
