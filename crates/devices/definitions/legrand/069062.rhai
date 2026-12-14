// Legrand 069062 — Door and window contact sensor
// Port of the zigbee-herdsman-converters definition (src/devices/legrand.ts, "069062").

device(#{
    zigbee_model: [" MGSC - Contact Sensor"],
    model: "069062",
    vendor: "Legrand",
    description: "Door and window contact sensor",

    extend: [
        binary(#{ name: "contact", cluster: "genBinaryInput", attribute: "presentValue", value_on: [false, 1], value_off: [true, 0], description: "Indicates whether the contact is opened or closed", access: "STATE_GET", reporting: #{ min: "MIN", max: "MAX", change: 1 } }),
        battery(#{ percentage: true, percentage_reporting: false, voltage: true, voltage_reporting: false, voltage_to_percentage: "3V_2100" }),
    ],
});
