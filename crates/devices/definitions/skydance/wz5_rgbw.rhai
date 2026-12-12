// Skydance WZ5_rgbw — Zigbee & RF 5 in 1 LED controller (RGBW mode)
// Port of the zigbee-herdsman-converters definition (src/devices/skydance.ts, "WZ5_rgbw").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_3thxjahu" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_g9jdneiu" },
    ],
    model: "WZ5_rgbw",
    vendor: "Skydance",
    description: "Zigbee & RF 5 in 1 LED controller (RGBW mode)",
    separate_white: true,

    exposes: [
        e::light().with_brightness().with_color(["hs"]).set_access("state", access::STATE_SET).set_access("brightness", access::STATE_SET).set_access("color_hs", access::STATE_SET),
        e::numeric("white_brightness", access::STATE_SET).with_description("White brightness of this light").with_value_min(0).with_value_max(254),
    ],

    from_zigbee: [tuya::fz_tuya_light_wz5()],
    to_zigbee: [tuya::tz_tuya_dimmer_state(), tuya::tz_tuya_light_wz5()],
});
