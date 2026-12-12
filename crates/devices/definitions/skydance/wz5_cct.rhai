// Skydance WZ5_cct — Zigbee & RF 5 in 1 LED controller (CCT mode)
// Port of the zigbee-herdsman-converters definition (src/devices/skydance.ts, "WZ5_cct").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_gz3n0tzf" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_nthosjmx" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_na98lvjp" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_2gtsuokt" },
    ],
    model: "WZ5_cct",
    vendor: "Skydance",
    description: "Zigbee & RF 5 in 1 LED controller (CCT mode)",
    white_label: [
        #{ vendor: "Ltech", model: "TY-75-24-G2Z2_CCT", description: "150W 24V Zigbee CV tunable white LED driver", fingerprint: [#{ manufacturer_name: "_TZE200_na98lvjp" }] },
        #{ vendor: "Ltech", model: "SE-20-250-1000-W2Z2", description: "LED (CCT mode)", fingerprint: [#{ manufacturer_name: "_TZE200_2gtsuokt" }] },
    ],

    exposes: [
        e::light().with_brightness().with_color_temp([250, 454]).set_access("state", access::STATE_SET).set_access("brightness", access::STATE_SET).set_access("color_temp", access::STATE_SET),
    ],

    from_zigbee: [tuya::fz_tuya_light_wz5()],
    to_zigbee: [tuya::tz_tuya_dimmer_state(), tuya::tz_tuya_light_wz5()],
});
