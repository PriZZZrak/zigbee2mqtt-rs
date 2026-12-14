// Heiman D1-EFA — Smart door sensor
// Port of the zigbee-herdsman-converters definition (src/devices/heiman.ts, "D1-EFA").

device(#{
    zigbee_model: ["D1-EF2-3.0"],
    model: "D1-EFA",
    vendor: "Heiman",
    description: "Smart door sensor",

    extend: [
        battery(),
        ias_zone_alarm(#{ zone_type: "contact", zone_attributes: ["alarm_1", "battery_low", "tamper"] }),
    ],
});
