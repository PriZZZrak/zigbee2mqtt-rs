// Skydance WZ5_rgbcct — Zigbee & RF 5 in 1 LED controller (RGB+CCT mode)
// Port of the zigbee-herdsman-converters definition (src/devices/skydance.ts, "WZ5_rgbcct").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_mde0utnv" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_aa9awrng" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_zhiqbr7l" },
    ],
    model: "WZ5_rgbcct",
    vendor: "Skydance",
    description: "Zigbee & RF 5 in 1 LED controller (RGB+CCT mode)",
    separate_white: true,

    exposes: [
        e::light().with_brightness().with_color(["hs"]).with_color_temp([250, 454]).set_access("state", access::STATE_SET).set_access("brightness", access::STATE_SET).set_access("color_hs", access::STATE_SET).set_access("color_temp", access::STATE_SET),
        e::numeric("white_brightness", access::STATE_SET).with_description("White brightness of this light").with_value_min(0).with_value_max(254),
    ],

    from_zigbee: [tuya::fz_tuya_light_wz5()],
    to_zigbee: [tuya::tz_tuya_dimmer_state(), tuya::tz_tuya_light_wz5()],
});
