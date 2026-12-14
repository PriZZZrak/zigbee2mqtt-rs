// Slacky-DIY OS_Thermostat_r0b — Open source thermostat based on Tuya
// Port of the zigbee-herdsman-converters definition (src/devices/slacky_diy.ts, "OS_Thermostat_r0b").

import "local";

device(#{
    zigbee_model: ["OS_Thermostat_r0b"],
    model: "OS_Thermostat_r0b",
    vendor: "Slacky-DIY",
    description: "Open source thermostat based on Tuya",
    ota: true,

    extend: local::os_thermostat(["setpoint", "schedule"]),
});
