// Philips 929003736801 — Hue White and Color Ambiance Datura Ceiling Light Rectangle
// Port of the zigbee-herdsman-converters definition (src/devices/philips.ts, "929003736801").

device(#{
    zigbee_model: ["929003736801_01", "929003736801_02"],
    model: "929003736801",
    vendor: "Philips",
    description: "Hue White and Color Ambiance Datura Ceiling Light Rectangle",
    ota: true,

    extend: [
        philips_light(#{ turns_off_at_brightness1: true, color_temp: #{ range: [153, 500] }, color: #{ modes: ["xy", "hs"], enhanced_hue: true }, effect: false, hue_effect: true }),
        identify(),
    ],
});
