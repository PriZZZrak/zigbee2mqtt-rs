// Heiman HS-720ES-ZB — Smart carbon monoxide alarm
// Port of the zigbee-herdsman-converters definition (src/devices/heiman.ts, "HS-720ES-ZB").

device(#{
    zigbee_model: ["JM720ES-EF-3.0"],
    model: "HS-720ES-ZB",
    vendor: "Heiman",
    description: "Smart carbon monoxide alarm",

    extend: [
        battery(),
        identify(),
        ias_zone_alarm(#{ zone_type: "carbon_monoxide", zone_attributes: ["alarm_1", "tamper", "battery_low"] }),
        ias_warning(),
    ],
});
