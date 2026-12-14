// Sunricher SR-ZG9021A — Smart plug with power monitoring and temperature measurement
// Port of the zigbee-herdsman-converters definition (src/devices/sunricher.ts, "SR-ZG9021A").

device(#{
    fingerprint: [
        #{ model_id: "HK-LN-SOCKET-A", manufacturer_name: "Sunricher" },
    ],
    model: "SR-ZG9021A",
    vendor: "Sunricher",
    description: "Smart plug with power monitoring and temperature measurement",

    extend: [
        on_off(),
        electricity_meter(),
        temperature(),
    ],
});
