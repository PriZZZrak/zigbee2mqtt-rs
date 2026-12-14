// Philips 929004456604 — Hue Festavia curtain lights (1.35 x 2 meter with 250 LEDs)
// Port of the zigbee-herdsman-converters definition (src/devices/philips.ts, "929004456604").

device(#{
    zigbee_model: ["LCX049"],
    model: "929004456604",
    vendor: "Philips",
    description: "Hue Festavia curtain lights (1.35 x 2 meter with 250 LEDs)",
    ota: true,

    extend: [
        philips_light(#{ turns_off_at_brightness1: true, color_temp: #{ range: [153, 500] }, color: #{ modes: ["xy", "hs"], enhanced_hue: true }, effect: false, hue_effect: true, gradient: true }),
        identify(),
    ],
});
