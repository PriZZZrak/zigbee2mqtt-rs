// Nova Digital SA-WK 4X4 — 6-channel Zigbee smart switch
// Port of the zigbee-herdsman-converters definition (src/devices/nova_digital.ts, "SA-WK 4X4").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_bb5xlia1" },
    ],
    model: "SA-WK 4X4",
    vendor: "Nova Digital",
    description: "6-channel Zigbee smart switch",
    endpoints: #{ l1: 1, l2: 1, l3: 1, l4: 1, l5: 1, l6: 1, master: 1 },
    multi_endpoint: true,

    exposes: [
        e::switch_().with_endpoint("l1"),
        e::switch_().with_endpoint("l2"),
        e::switch_().with_endpoint("l3"),
        e::switch_().with_endpoint("l4"),
        e::switch_().with_endpoint("l5"),
        e::switch_().with_endpoint("l6"),
        e::switch_().with_endpoint("master"),
        e::enum_("relay_status", access::STATE_SET, ["off", "on", "memory"]).with_description("Relay state after power restoration"),
        e::numeric("countdown_l1", access::STATE_SET).with_unit("s").with_value_min(0).with_value_max(43200).with_value_step(1),
        e::numeric("countdown_l2", access::STATE_SET).with_unit("s").with_value_min(0).with_value_max(43200).with_value_step(1),
        e::numeric("countdown_l3", access::STATE_SET).with_unit("s").with_value_min(0).with_value_max(43200).with_value_step(1),
        e::numeric("countdown_l4", access::STATE_SET).with_unit("s").with_value_min(0).with_value_max(43200).with_value_step(1),
        e::numeric("countdown_l5", access::STATE_SET).with_unit("s").with_value_min(0).with_value_max(43200).with_value_step(1),
        e::numeric("countdown_l6", access::STATE_SET).with_unit("s").with_value_min(0).with_value_max(43200).with_value_step(1),
        e::enum_("light_mode", access::STATE_SET, ["none", "relay", "pos"]).with_description("LED indicator operating mode"),
    ],

    extend: [
        tuya::base(),
        tuya::datapoints([
            [1, "state_l1", "onOff"],
            [2, "state_l2", "onOff"],
            [3, "state_l3", "onOff"],
            [4, "state_l4", "onOff"],
            [5, "state_l5", "onOff"],
            [6, "state_l6", "onOff"],
            [101, "state_master", "onOff"],
            [14, "relay_status", #{ lookup: #{ "off": tuya::enum_(0), "on": tuya::enum_(1), "memory": tuya::enum_(2) } }],
            [7, "countdown_l1", "raw"],
            [8, "countdown_l2", "raw"],
            [9, "countdown_l3", "raw"],
            [10, "countdown_l4", "raw"],
            [11, "countdown_l5", "raw"],
            [12, "countdown_l6", "raw"],
            [15, "light_mode", #{ lookup: #{ "none": tuya::enum_(0), "relay": tuya::enum_(1), "pos": tuya::enum_(2) } }],
        ]),
    ],
});
