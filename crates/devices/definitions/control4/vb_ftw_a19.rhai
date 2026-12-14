// Control4 VB-FTW-A19 — Vibrant tunable white A19 lamp
// Port of the zigbee-herdsman-converters definition (src/devices/control4.ts, "VB-FTW-A19").

device(#{
    zigbee_model: ["C4-VB-FTW-A19"],
    model: "VB-FTW-A19",
    vendor: "Control4",
    description: "Vibrant tunable white A19 lamp",
    ota: true,

    extend: [
        identify(),
        control4_vibrant_light(#{ color_temp: #{ range: [153, 555] } }),
    ],
});
