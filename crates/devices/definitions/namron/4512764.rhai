// Namron 4512764 — Zigbee water leak sensor
// Port of the zigbee-herdsman-converters definition (src/devices/namron.ts, "4512764").

device(#{
    zigbee_model: ["4512764"],
    model: "4512764",
    vendor: "Namron",
    description: "Zigbee water leak sensor",
    ota: true,

    extend: [
        battery(),
        ias_zone_alarm(#{ zone_type: "water_leak", zone_attributes: ["alarm_1", "battery_low"] }),
    ],
});
