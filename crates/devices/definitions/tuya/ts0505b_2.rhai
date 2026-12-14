// Tuya TS0505B_2 — Zigbee GU10/E14 5W smart bulb
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "TS0505B_2").

device(#{
    fingerprint: [
        #{ model_id: "TS0505B", manufacturer_name: "_TZ3210_it1u8ahz" },
        #{ model_id: "TS0505B", manufacturer_name: "_TZB210_azjhlyvy" },
    ],
    model: "TS0505B_2",
    vendor: "Tuya",
    description: "Zigbee GU10/E14 5W smart bulb",
    white_label: [
        #{ vendor: "MiBoxer", model: "FUTC04ZR", description: "6W RGB+CCT LED garden light (Zigbee 3.0 + 2.4G)", fingerprint: [#{ manufacturer_name: "_TZB210_azjhlyvy" }] },
    ],

    extend: [
        tuya::light(#{ color_temp: #{ range: [153, 500] }, color: #{ modes: ["hs"], apply_red_fix: true } }),
    ],

    configure: [
        zcl::save_attributes("lightingColorCtrl", #{ colorCapabilities: 29 }, #{ endpoint: 1 }),
    ],
});
