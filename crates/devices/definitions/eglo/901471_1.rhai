// EGLO 901471_1 — ROVITO-Z ceiling light (variant without separate RGB endpoint)
// Port of the zigbee-herdsman-converters definition (src/devices/eglo.ts, "901471_1").

device(#{
    fingerprint: [
        #{ model_id: "EBF-RGB-ZMB-CLB", manufacturer_name: "AwoX", endpoints: [#{ id: 1, profile_id: 260 }, #{ id: 3, profile_id: 4751 }, #{ id: 242, profile_id: 41440 }] },
    ],
    model: "901471_1",
    vendor: "EGLO",
    description: "ROVITO-Z ceiling light (variant without separate RGB endpoint)",

    extend: [
        light(#{ color_temp: #{ range: [153, 370] }, color: #{ modes: ["xy", "hs"], enhanced_hue: true } }),
    ],
});
