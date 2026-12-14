// Lincukoo N02-Z10T — Smart Noise Sensor
// Port of the zigbee-herdsman-converters definition (src/devices/lincukoo.ts, "N02-Z10T").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE2841000000_yfttaycl" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_yfttaycl" },
    ],
    model: "N02-Z10T",
    vendor: "Lincukoo",
    description: "Smart Noise Sensor",

    exposes: [
        e::numeric("sound_value", access::STATE).with_unit("dB").with_description("Current measured sound level").with_value_min(60).with_value_max(130).with_value_step(1),
        e::enum_("action", access::STATE, ["low", "high"]).with_description("Noise status, high = above report threshold"),
        e::battery(),
        e::numeric("noise_report_threshold", access::STATE_SET).with_unit("dB").with_description("Sound level that triggers a high-noise report").with_value_min(80).with_value_max(130).with_value_step(1),
        e::numeric("noise_change_threshold", access::STATE_SET).with_unit("dB").with_description("Minimum sound level change that triggers an extra report").with_value_min(5).with_value_max(20).with_value_step(1),
        e::numeric("noise_hold_time", access::STATE_SET).with_unit("s").with_description("How long the level must stay above threshold before reporting").with_value_min(10).with_value_max(300).with_value_step(1),
        e::binary("indicator", access::STATE_SET, "ON", "OFF").with_description("Indicator LED"),
    ],

    extend: [
        tuya::base(),
        tuya::datapoints([
            [1, "sound_value", "raw"],
            [8, "action", #{ lookup: #{ "low": tuya::enum_(0), "high": tuya::enum_(1) } }],
            [12, "battery", "raw"],
            [14, "noise_report_threshold", "raw"],
            [21, "noise_change_threshold", "raw"],
            [22, "noise_hold_time", "raw"],
            [23, "indicator", "onOff"],
        ]),
    ],
});
