// Philips 929003858301 — Hue Festavia globe outdoor string lights (7 meter with 8 bulbs)
// Port of the zigbee-herdsman-converters definition (src/devices/philips.ts, "929003858301").

device(#{
    zigbee_model: ["LCX026"],
    model: "929003858301",
    vendor: "Philips",
    description: "Hue Festavia globe outdoor string lights (7 meter with 8 bulbs)",
    ota: true,

    extend: [
        philips_light(#{ turns_off_at_brightness1: true, color_temp: #{ range: [50, 1000] }, color: #{ modes: ["xy", "hs"], enhanced_hue: true }, effect: false, hue_effect: true, gradient: true }),
        identify(),
    ],
});
