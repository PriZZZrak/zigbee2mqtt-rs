// Tuya MG-DIM02Z — Zigbee dimmer module with power monitoring
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "MG-DIM02Z").

import "local";

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_da26abzz" },
    ],
    model: "MG-DIM02Z",
    vendor: "Tuya",
    description: "Zigbee dimmer module with power monitoring",

    exposes: [
        e::light().with_brightness(),
        e::numeric("min_brightness", access::STATE_SET).with_description("Minimum brightness limit").with_value_min(10).with_value_max(1000).with_value_step(10),
        e::numeric("max_brightness", access::STATE_SET).with_description("Maximum brightness limit").with_value_min(10).with_value_max(1000).with_value_step(10),
        e::enum_("power_on_state", access::STATE_SET, ["memory", "power_on", "power_off"]).with_description("Power-on state after power loss"),
        e::power(),
        e::current(),
        e::voltage(),
    ],

    extend: [
        tuya::base(),
        tuya::datapoints([
            [141, "state", "onOff", #{ skip: "state_on_and_brightness_present" }],
            [142, "brightness", #{
                from: "scale0_254to0_1000",
                to: |v, meta| {
                    assert_number(v, "brightness");
                    let opts = #{ seq: 1 };
                    if v <= 0 { return [tuya::send_dp(141, tuya::DP_BOOL, false, opts)]; }
                    let level = if v < 1 { 1 } else if v > 254 { 254 } else { v };
                    let actions = [];
                    if meta.message.state == () { actions.push(tuya::send_dp(141, tuya::DP_BOOL, true, opts)); }
                    actions.push(tuya::send_dp(142, tuya::DP_VALUE, local::map_number_range(level, 0, 254, 0, 1000), opts));
                    actions
                },
            }],
            [143, "min_brightness", "raw"],
            [144, "max_brightness", "raw"],
            [146, "power_on_state", #{ lookup: #{ "power_off": tuya::enum_(0), "power_on": tuya::enum_(1), "memory": tuya::enum_(2) } }],
            [21, "current", "divideBy1000"],
            [22, "power", "divideBy10"],
            [23, "voltage", "divideBy10"],
        ]),
    ],
});
