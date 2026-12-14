// Tuya TS0301_dual_rail — Top-down bottom-up dual motor shade
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "TS0301_dual_rail").

// `dualRailPosition(rail)`: the current position datapoint (top 3, bottom 102). The decoded
// value loses the datatype and length: the last valid raw report of the rail in the message is
// used (a number of 4 bytes, at most 100).
fn rail_position(rail) {
    #{ from: |v, meta| {
        let dp = if rail == "top" { 3 } else { 102 };
        let report = ();
        for entry in meta.msg?.data?.dpValues ?? [] {
            if entry.dp == dp && entry.datatype == tuya::DP_VALUE && entry.data.len() == 4
                && tuya::dp_value(entry) <= 100 {
                report = entry;
            }
        }
        if report == () { return (); }
        let n = tuya::dp_value(report);
        let invert = meta.options.invert_cover ?? false;
        // `coverPosition` (top) / `coverPositionInverted` (bottom)
        let position = if (rail == "top") == invert { 100 - n } else { n };
        let result = #{};
        result[`state_${rail}`] = if position == 0 { "CLOSE" } else { "OPEN" };
        result[`position_${rail}`] = position;
        result
    } }
}

device(#{
    fingerprint: [
        #{ model_id: "TS0301", manufacturer_name: "_TZE210_inpjmc0h" },
        #{ model_id: "TS0301", manufacturer_name: "_TZE210_yqwse3h5" },
        #{ model_id: "YKV24SAED", manufacturer_name: "Yooksmart" },
    ],
    model: "TS0301_dual_rail",
    vendor: "Tuya",
    description: "Top-down bottom-up dual motor shade",
    white_label: [
        #{ vendor: "Yooksmart", model: "YKV24SAED", fingerprint: [#{ model_id: "YKV24SAED", manufacturer_name: "Yooksmart" }] },
    ],

    exposes: [
        e::cover().with_position().set_access("position", access::STATE_SET).with_description("Bottom rail").with_endpoint("bottom"),
        e::cover().with_position().set_access("position", access::STATE_SET).with_description("Top rail").with_endpoint("top"),
        e::battery(),
    ],

    extend: [
        tuya::base(),
        device_endpoints(#{ endpoints: [["bottom", 1], ["top", 1]] }),
        // Control and set position datapoints are write-only, only the current position
        // datapoints publish state. The top rail's state commands are reversed for Home
        // Assistant compatibility with top-down operation.
        tuya::dual_rail_datapoints([
            [109, "state_bottom", #{ to: |v, meta| get_from_lookup(v, #{ "OPEN": tuya::enum_(0), "CLOSE": tuya::enum_(1), "STOP": tuya::enum_(2) }) }, #{ optimistic: false }],
            [101, "position_bottom", #{ to: |v, meta| if meta.options.invert_cover ?? false { v } else { 100 - v } }, #{ optimistic: false }],
            [102, (), rail_position("bottom")],
            [1, "state_top", #{ to: |v, meta| get_from_lookup(v, #{ "OPEN": tuya::enum_(1), "CLOSE": tuya::enum_(0), "STOP": tuya::enum_(2) }) }, #{ optimistic: false }],
            [2, "position_top", #{ to: |v, meta| if meta.options.invert_cover ?? false { 100 - v } else { v } }, #{ optimistic: false }],
            [3, (), rail_position("top")],
            [13, "battery", "raw"],
        ]),
    ],
});
