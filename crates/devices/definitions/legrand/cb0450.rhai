// Legrand CB0450 — Céliane with Netatmo indoor temperature and humidity sensor
// Port of the zigbee-herdsman-converters definition (src/devices/legrand.ts, "CB0450").

device(#{
    zigbee_model: [" MGSI - Indoor Sensor"],
    model: "CB0450",
    vendor: "Legrand",
    description: "Céliane with Netatmo indoor temperature and humidity sensor",

    extend: [
        temperature(),
        humidity(),
        battery(#{ percentage: true, percentage_reporting: false, voltage: true, voltage_reporting: false, voltage_to_percentage: "3V_2100" }),
    ],
});
