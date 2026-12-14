// Namron 4512762 — Zigbee Door Sensor
// Port of the zigbee-herdsman-converters definition (src/devices/namron.ts, "4512762").

device(#{
    zigbee_model: ["4512762"],
    model: "4512762",
    vendor: "Namron",
    description: "Zigbee Door Sensor",
    ota: true,

    extend: [
        battery(#{ voltage: true, voltage_reporting: true }),
        ias_zone_alarm(#{ zone_type: "contact", zone_attributes: ["alarm_1"] }),
    ],
});
