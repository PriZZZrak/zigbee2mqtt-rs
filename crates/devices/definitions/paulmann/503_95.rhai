// Paulmann 503.95 — SmartHome E27 Edison Bulb Filament 7W 806lm, tuneable white 2200K-6500K
// Port of the zigbee-herdsman-converters definition (src/devices/paulmann.ts, "503.95").

device(#{
    fingerprint: [
        #{ model_id: "CCT Light", manufacturer_name: "Paulmann lamp", date_code: "20200710", hardware_version: 21, sw_build_id: "00.00.01", priority: 1 },
    ],
    model: "503.95",
    vendor: "Paulmann",
    description: "SmartHome E27 Edison Bulb Filament 7W 806lm, tuneable white 2200K-6500K",

    extend: [
        identify(),
        light(#{ color_temp: #{ range: [153, 454] } }),
    ],
});
