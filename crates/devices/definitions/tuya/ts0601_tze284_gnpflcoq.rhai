// Tuya TS0601_TZE284_gnpflcoq — 4-in-1 mmWave presence sensor
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "TS0601_TZE284_gnpflcoq").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_gnpflcoq" },
    ],
    model: "TS0601_TZE284_gnpflcoq",
    vendor: "Tuya",
    description: "4-in-1 mmWave presence sensor",

    exposes: [
        e::binary("presence", access::STATE, true, false).with_description("Indicates whether the device detected presence"),
        e::illuminance(),
        e::temperature(),
        e::humidity(),
        e::battery(),
        e::enum_("sensitivity", access::STATE_SET, ["low", "middle", "high"]).with_description("Radar sensitivity"),
        e::numeric("fading_time", access::STATE_SET).with_unit("s").with_description("Delay before vacant").with_value_min(10).with_value_max(180),
    ],

    extend: [
        tuya::base(),
        tuya::datapoints([
            [1, "presence", "trueFalse0"],
            [4, "battery", "raw"],
            [7, "temperature", "divideBy10"],
            [8, "humidity", "raw"],
            [9, "sensitivity", #{ lookup: #{ "low": tuya::enum_(0), "middle": tuya::enum_(1), "high": tuya::enum_(2) } }],
            [11, "illuminance", "raw"],
            [12, "fading_time", "raw"],
        ]),
    ],
});
