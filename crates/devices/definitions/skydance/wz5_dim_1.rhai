// Skydance WZ5_dim_1 — Zigbee & RF 5 in 1 LED controller (DIM mode)
// Port of the zigbee-herdsman-converters definition (src/devices/skydance.ts, "WZ5_dim_1").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_6qoazbre" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_fcooykb4" },
    ],
    model: "WZ5_dim_1",
    vendor: "Skydance",
    description: "Zigbee & RF 5 in 1 LED controller (DIM mode)",

    exposes: [
        e::light().with_brightness().set_access("state", access::STATE_SET).set_access("brightness", access::STATE_SET),
    ],

    from_zigbee: [tuya::fz_tuya_light_wz5()],
    to_zigbee: [tuya::tz_tuya_dimmer_state(), tuya::tz_tuya_light_wz5()],
});
