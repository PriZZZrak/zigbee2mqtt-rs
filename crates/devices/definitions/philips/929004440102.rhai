// Philips 929004440102 — Hue wall light module for Nanoleaf Shapes
// Port of the zigbee-herdsman-converters definition (src/devices/philips.ts, "929004440102").

device(#{
    zigbee_model: ["NGC001"],
    model: "929004440102",
    vendor: "Philips",
    description: "Hue wall light module for Nanoleaf Shapes",
    ota: true,

    extend: [
        philips_light(#{ turns_off_at_brightness1: true, color_temp: #{ range: [50, 1000] }, color: #{ modes: ["xy", "hs"], enhanced_hue: true }, effect: false, hue_effect: true, gradient: true }),
        identify(),
    ],
});
