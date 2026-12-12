// Skydance WZ5_rgb — Zigbee & RF 5 in 1 LED controller (RGB mode)
// Port of the zigbee-herdsman-converters definition (src/devices/skydance.ts, "WZ5_rgb").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_9hghastn" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_9mt3kgn0" },
    ],
    model: "WZ5_rgb",
    vendor: "Skydance",
    description: "Zigbee & RF 5 in 1 LED controller (RGB mode)",

    exposes: [
        e::light().with_brightness().with_color(["hs"]).set_access("state", access::STATE_SET).set_access("brightness", access::STATE_SET).set_access("color_hs", access::STATE_SET),
    ],

    from_zigbee: [tuya::fz_tuya_light_wz5()],
    to_zigbee: [tuya::tz_tuya_dimmer_state(), tuya::tz_tuya_light_wz5()],
});
