// Slacky-DIY OS_Thermostat_r01 — Open source thermostat based on Tuya
// Port of the zigbee-herdsman-converters definition (src/devices/slacky_diy.ts, "OS_Thermostat_r01").

import "local";

device(#{
    zigbee_model: ["OS_Thermostat_r01", "OS_Thermostat_r02", "OS_Thermostat_r03", "OS_Thermostat_r05"],
    model: "OS_Thermostat_r01",
    vendor: "Slacky-DIY",
    description: "Open source thermostat based on Tuya",
    white_label: [
        #{ vendor: "Slacky-DIY", model: "OS_Thermostat_r02", fingerprint: [#{ model_id: "OS_Thermostat_r02" }] },
        #{ vendor: "Slacky-DIY", model: "OS_Thermostat_r03", fingerprint: [#{ model_id: "OS_Thermostat_r03" }] },
        #{ vendor: "Slacky-DIY", model: "OS_Thermostat_r05", fingerprint: [#{ model_id: "OS_Thermostat_r05" }] },
    ],
    ota: true,

    extend: local::os_thermostat(["setpoint", "schedule", "eco", "schedule_with_eco"]) + [
        local::os_thermostat_alarm_count(),
    ],
});
