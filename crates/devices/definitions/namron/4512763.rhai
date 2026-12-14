// Namron 4512763 — Zigbee movement sensor
// Port of the zigbee-herdsman-converters definition (src/devices/namron.ts, "4512763").

device(#{
    zigbee_model: ["4512763"],
    model: "4512763",
    vendor: "Namron",
    description: "Zigbee movement sensor",
    ota: true,

    extend: [
        battery(#{ voltage: true, low_status: true }),
        ias_zone_alarm(#{ zone_type: "occupancy", zone_attributes: ["alarm_1", "tamper"] }),
    ],
});
