// HOBEIAN ZG-107Z — TOF ranging sensor
// Port of the zigbee-herdsman-converters definition (src/devices/hobeian.ts, "ZG-107Z").

device(#{
    zigbee_model: ["ZG-107Z"],
    model: "ZG-107Z",
    vendor: "HOBEIAN",
    description: "TOF ranging sensor",

    exposes: [
        e::numeric("tof_distance", access::STATE).with_unit("m").with_description("TOF distance"),
        e::numeric("fill_percent", access::STATE).with_unit("%").with_description("Fill(Liquid level) ratio"),
        e::numeric("fill_depth", access::STATE).with_unit("m").with_description("Fill depth"),
        e::enum_("fill_state", access::STATE, ["normal", "low", "high"]).with_description("Fill(Liquid level) status"),
        e::enum_("distance_measurement", access::SET, ["measurement"]).with_description("Active distance measurement (online mode needs to be enabled)"),
        e::binary("online_mode", access::STATE_SET, "ON", "OFF").with_description("Real-time online,POLL_RATE=4s~10s"),
        e::battery(),
        e::numeric("installation_height", access::STATE_SET).with_unit("m").with_description("Distance from sensor to bottom of the tank").with_value_min(0).with_value_max(5).with_value_step(0.001),
        e::numeric("fill_depth_max", access::STATE_SET).with_unit("m").with_description("Maximum tank depth,Fill depth= Max Fill Depth -TOF Distance +(Installation height - Max Fill Depth)").with_value_min(0).with_value_max(5).with_value_step(0.001),
        e::numeric("min_set", access::STATE_SET).with_unit("%").with_description("Fill minimum percentage threshold").with_category("config").with_value_min(0).with_value_max(100).with_value_step(1),
        e::numeric("max_set", access::STATE_SET).with_unit("%").with_description("Fill maximum percentage threshold").with_category("config").with_value_min(0).with_value_max(100).with_value_step(1),
        e::numeric("distance_sampling", access::STATE_SET).with_unit("s").with_description("Distance sampling interval").with_value_min(0).with_value_max(3600).with_value_step(1),
        e::numeric("upload_threshold", access::STATE_SET).with_unit("mm").with_description("Difference threshold for distance information upload").with_value_min(5).with_value_max(1000).with_value_step(1),
        e::numeric("distance_calibration", access::STATE_SET).with_unit("m").with_description("TOF distance calibration").with_value_min(-1).with_value_max(1).with_value_step(0.001),
    ],

    extend: [
        tuya::base(),
        tuya::datapoints([
            [104, "tof_distance", "divideBy1000"],
            [22, "fill_percent", "raw"],
            [2, "fill_depth", "divideBy1000"],
            [1, "fill_state", #{ lookup: #{ "normal": 0, "low": 1, "high": 2 } }],
            [105, "distance_measurement", #{ lookup: #{ "measurement": 0 } }],
            [106, "online_mode", "onOff"],
            [5, "battery", "raw"],
            [19, "installation_height", "divideBy1000"],
            [21, "fill_depth_max", "divideBy1000"],
            [8, "min_set", "raw"],
            [7, "max_set", "raw"],
            [102, "distance_sampling", "raw"],
            [103, "upload_threshold", "raw"],
            [107, "distance_calibration", "divideBy1000"],
        ]),
    ],
});
