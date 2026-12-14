// Innr FL 290 C — Lightstrip colour, 10m
// Port of the zigbee-herdsman-converters definition (src/devices/innr.ts, "FL 290 C").

device(#{
    zigbee_model: ["FL 290 C"],
    model: "FL 290 C",
    vendor: "Innr",
    description: "Lightstrip colour, 10m",
    ota: true,

    extend: [
        light(#{ color_temp: #{ range: [50, 1000] }, color: #{ modes: ["xy", "hs"], enhanced_hue: true } }),
    ],
});
