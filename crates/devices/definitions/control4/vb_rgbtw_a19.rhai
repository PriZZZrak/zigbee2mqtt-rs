// Control4 VB-RGBTW-A19 — Vibrant RGB tunable white A19 lamp
// Port of the zigbee-herdsman-converters definition (src/devices/control4.ts, "VB-RGBTW-A19").

device(#{
    zigbee_model: ["C4-VB-RGBTW-A19"],
    model: "VB-RGBTW-A19",
    vendor: "Control4",
    description: "Vibrant RGB tunable white A19 lamp",
    ota: true,

    extend: [
        identify(),
        control4_vibrant_light(#{ color_temp: #{ range: [153, 555] }, color: #{ modes: ["xy"] } }),
    ],
});
