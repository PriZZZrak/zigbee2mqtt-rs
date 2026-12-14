// EGLO 12242 — ST64 adjustable white filament bulb
// Port of the zigbee-herdsman-converters definition (src/devices/eglo.ts, "12242").

device(#{
    zigbee_model: ["ESMLFzm_w6_TW"],
    model: "12242",
    vendor: "EGLO",
    description: "ST64 adjustable white filament bulb",
    white_label: [
        #{ vendor: "EGLO", model: "12245", description: "G125 globe adjustable white filament bulb" },
    ],

    extend: [
        light(#{ color_temp: #{ range: [153, 454] }, level_config: #{ features: ["current_level_startup"] } }),
    ],
});
