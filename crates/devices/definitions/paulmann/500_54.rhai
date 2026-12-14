// Paulmann 500.54 — SmartHome E27 Bulb Opal 7,5W 650lm, RGB and tuneable white 2700K-6500K
// Port of the zigbee-herdsman-converters definition (src/devices/paulmann.ts, "500.54").

device(#{
    fingerprint: [
        #{ model_id: "RGBW light ", manufacturer_name: "Paulmann Licht GmbH ", sw_build_id: "1218-0909", date_code: "Jan 24 2019", priority: 1 },
    ],
    model: "500.54",
    vendor: "Paulmann",
    description: "SmartHome E27 Bulb Opal 7,5W 650lm, RGB and tuneable white 2700K-6500K",

    extend: [
        identify(),
        light(#{ power_on_behavior: false, color_temp: #{ range: [153, 370], startup: false }, color: #{ modes: ["xy", "hs"], enhanced_hue: true } }),
    ],
});
