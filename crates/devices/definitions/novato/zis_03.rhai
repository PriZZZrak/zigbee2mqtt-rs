// Novato ZIS-03 — 24 GHz radar human presence sensor with relay output
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "ZIS-03").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_izy1g1mb" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_f2rflfa6" },
    ],
    model: "ZIS-03",
    vendor: "Novato",
    description: "24 GHz radar human presence sensor with relay output",
    white_label: [
        #{ vendor: "Novato", model: "ZIS-04", description: "24 GHz radar human presence sensor with relay output", fingerprint: [#{ manufacturer_name: "_TZE204_f2rflfa6" }] },
    ],

    exposes: |device, options| {
        let exposes = [
            e::binary("presence", access::STATE, true, false).with_description("Indicates whether the device detected presence"),
            e::illuminance(),
        ];
        if device.manufacturer_name == "_TZE204_f2rflfa6" {
            exposes += [
                e::numeric("detection_distance", access::STATE).with_unit("m").with_description("Live distance to detected person"),
            ];
        }
        exposes += [
            e::binary("radar", access::STATE_SET, "ON", "OFF").with_description("Enable/disable radar detection"),
            e::numeric("detection_range", access::STATE_SET).with_description("Detection range level (1=closest, 7=furthest)").with_value_min(1).with_value_max(7).with_value_step(1),
            e::enum_("sensitivity", access::STATE_SET, ["low", "medium", "high", "max"]).with_description("Radar sensitivity"),
            e::enum_("detection_area", access::STATE_SET, ["all", "left", "right"]).with_description("Active detection zone"),
            e::numeric("fading_time", access::STATE_SET).with_unit("s").with_description("Delay before reporting absence (s)").with_value_min(2).with_value_max(3600).with_value_step(1),
            e::binary("indicator", access::STATE_SET, "ON", "OFF").with_description("LED status indicator"),
            e::binary("presence_switch", access::STATE_SET, "ON", "OFF").with_description("Presence relay output (relay variants only)"),
            e::numeric("compensation_coefficient", access::STATE_SET).with_description("Illuminance compensation multiplier (1x-10x)").with_category("config").with_value_min(1).with_value_max(10).with_value_step(1),
            e::binary("state_reversal", access::STATE_SET, "ON", "OFF").with_description("Invert the presence output signal").with_category("config"),
        ];
        exposes
    },

    extend: [
        tuya::base(),
        tuya::datapoints([
            [1, "presence", #{ from: |v, meta| v == 1 }],
            [4, "detection_range", "raw"],
            [101, "detection_distance", "raw"],
            [102, "indicator", "onOff"],
            [103, "illuminance", "raw"],
            [104, "fading_time", "raw"],
            [106, "compensation_coefficient", "raw"],
            [107, "presence_switch", "onOff"],
            [108, "radar", "onOff"],
            [111, "detection_area", #{ lookup: #{ "all": tuya::enum_(0), "left": tuya::enum_(1), "right": tuya::enum_(2) } }],
            [112, "state_reversal", "onOff"],
            [113, "sensitivity", #{ lookup: #{ "low": tuya::enum_(0), "medium": tuya::enum_(1), "high": tuya::enum_(2), "max": tuya::enum_(3) } }],
        ]),
    ],

    configure: [
        tuya::send_dp(107, tuya::DP_BOOL, true),
        tuya::send_dp(108, tuya::DP_BOOL, true),
        tuya::send_dp(112, tuya::DP_BOOL, false),
    ],
});
