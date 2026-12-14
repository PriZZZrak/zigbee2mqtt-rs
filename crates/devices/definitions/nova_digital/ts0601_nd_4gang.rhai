// Nova Digital TS0601_ND_4Gang — 4-Gang Smart Touch Switch (Tuya TS0601)
// Port of the zigbee-herdsman-converters definition (src/devices/nova_digital.ts, "TS0601_ND_4Gang").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_tayx2ud6" },
    ],
    model: "TS0601_ND_4Gang",
    vendor: "Nova Digital",
    description: "4-Gang Smart Touch Switch (Tuya TS0601)",
    endpoints: #{ l1: 1, l2: 1, l3: 1, l4: 1 },
    multi_endpoint: true,

    exposes: [
        e::switch_().with_endpoint("l1"),
        e::switch_().with_endpoint("l2"),
        e::switch_().with_endpoint("l3"),
        e::switch_().with_endpoint("l4"),
        e::enum_("power_on_behavior", access::STATE_SET, ["off", "on", "previous"]).with_description("Power-on behavior"),
        e::enum_("backlight_mode", access::STATE_SET, ["off", "relay", "position"]).with_description("Backlight mode"),
        e::binary("backlight", access::STATE_SET, "ON", "OFF").with_description("Backlight on/off"),
    ],

    extend: [
        tuya::base(#{ time_start: "2000" }),
        tuya::datapoints([
            [1, "state_l1", "onOff"],
            [2, "state_l2", "onOff"],
            [3, "state_l3", "onOff"],
            [4, "state_l4", "onOff"],
            [14, "power_on_behavior", "powerOnBehaviorEnum"],
            [15, "backlight_mode", #{ lookup: #{ "off": tuya::enum_(0), "relay": tuya::enum_(1), "position": tuya::enum_(2) } }],
            [16, "backlight", "onOff"],
        ]),
    ],
});
