// Acuity Brands Lighting (ABL) CPXC 2X4 TUWH — Lithonia CPX Connect 2x4 smart tunable white LED troffer with integrated motion sensor
// Port of the zigbee-herdsman-converters definition (src/devices/acuity_brands_lighting.ts, "CPXC 2X4 TUWH").

device(#{
    zigbee_model: ["ABL-LIGHTSENSOR-Z-001"],
    model: "CPXC 2X4 TUWH",
    vendor: "Acuity Brands Lighting (ABL)",
    description: "Lithonia CPX Connect 2x4 smart tunable white LED troffer with integrated motion sensor",

    extend: [
        light(#{ color_temp: #{ range: [200, 370], startup: false }, effect: false }),
        occupancy(#{ reporting: false, pir_config: ["otu_delay", "uto_delay", "uto_threshold"] }),
    ],
});
