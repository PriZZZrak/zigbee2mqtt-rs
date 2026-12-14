// Sensy-One AirBee — Air quality sensor (CO2, temperature, humidity, pressure)
// Port of the zigbee-herdsman-converters definition (src/devices/sensy_one.ts, "AirBee").

device(#{
    zigbee_model: ["AirBee"],
    model: "AirBee",
    vendor: "Sensy-One",
    description: "Air quality sensor (CO2, temperature, humidity, pressure)",

    extend: [
        temperature(),
        humidity(),
        pressure(),
        numeric(#{ name: "co2", cluster: "msCO2", label: "CO2", attribute: "measuredValue", reporting: #{ min: "10_SECONDS", max: "1_HOUR", change: 5e-05 }, description: "Measured value", unit: "ppm", scale: 1e-06, access: "STATE_GET" }),
        identify(),
    ],
});
