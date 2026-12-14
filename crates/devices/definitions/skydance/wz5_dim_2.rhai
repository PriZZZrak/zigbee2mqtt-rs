// Skydance WZ5_dim_2 — Zigbee & RF 5 in 1 LED controller (DIM mode)
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "WZ5_dim_2").

device(#{
    fingerprint: [
        #{ model_id: "TS0505B", manufacturer_name: "_TZB210_3zfp8mki" },
    ],
    model: "WZ5_dim_2",
    vendor: "Skydance",
    description: "Zigbee & RF 5 in 1 LED controller (DIM mode)",
    to_zigbee: [tz::on_off(), tuya::tz_local_led_control()],

    extend: [
        tuya::light(#{ color_temp: #{ range: [153, 500] }, color: #{ modes: ["hs"] } }),
    ],

    configure: [
        zcl::save_attributes("lightingColorCtrl", #{ colorCapabilities: 29 }, #{ endpoint: 1 }),
    ],
});
