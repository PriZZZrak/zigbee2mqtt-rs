// Slacky-DIY OS_Thermostat_rK1 — Open source thermostat with external relay based on Tuya
// Port of the zigbee-herdsman-converters definition (src/devices/slacky_diy.ts, "OS_Thermostat_rK1").

import "local";

device(#{
    zigbee_model: ["OS_Thermostat_rK1"],
    model: "OS_Thermostat_rK1",
    vendor: "Slacky-DIY",
    description: "Open source thermostat with external relay based on Tuya",
    ota: true,

    extend: local::os_thermostat(["setpoint", "schedule", "eco", "schedule_with_eco"]) + [
        local::os_thermostat_alarm_count(),
        on_off(#{ power_on_behavior: false, endpoint_names: ["1", "2"], description: "External relay control (1) and its configuration (2)" }),
    ],
});
