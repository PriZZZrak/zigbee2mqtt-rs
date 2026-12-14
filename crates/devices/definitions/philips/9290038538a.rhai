// Philips 9290038538A — Hue white and color ambiance A19 1100lm E26
// Port of the zigbee-herdsman-converters definition (src/devices/philips.ts, "9290038538A").

device(#{
    zigbee_model: ["LCA024"],
    model: "9290038538A",
    vendor: "Philips",
    description: "Hue white and color ambiance A19 1100lm E26",
    ota: true,

    extend: [
        philips_light(#{ turns_off_at_brightness1: true, color_temp: #{ range: [50, 1000] }, color: #{ modes: ["xy", "hs"], enhanced_hue: true }, effect: false, hue_effect: true }),
        identify(),
    ],
});
