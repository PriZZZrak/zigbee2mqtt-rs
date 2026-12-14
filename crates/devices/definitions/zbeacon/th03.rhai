// Zbeacon TH03 — Temperature and humidity sensor
// Port of the zigbee-herdsman-converters definition (src/devices/zbeacon.ts, "TH03").

device(#{
    zigbee_model: ["TH03"],
    model: "TH03",
    vendor: "Zbeacon",
    description: "Temperature and humidity sensor",

    extend: [
        identify(),
        battery(),
        temperature(),
        humidity(),
    ],
});
