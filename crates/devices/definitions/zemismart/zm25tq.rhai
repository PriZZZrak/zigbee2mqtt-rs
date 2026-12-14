// Zemismart ZM25TQ — Tubular motor
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "ZM25TQ").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_fzo2pocs" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_fzo2pocs" },
    ],
    model: "ZM25TQ",
    vendor: "Zemismart",
    description: "Tubular motor",

    options: [
        e::binary("invert_cover", access::SET, true, false).with_description("Inverts the reported cover position and the state derived from it, false: open=100,close=0, true: open=0,close=100 (default false)."),
    ],

    exposes: [
        e::cover().with_position().set_access("position", access::STATE_SET),
        e::enum_("work_state", access::STATE, ["opening", "closing"]).with_description("Direction of the last movement"),
        e::binary("motor_fault", access::STATE, true, false).with_description("Motor fault, reported while a limit is not set"),
        e::enum_("reverse_direction", access::STATE_SET, ["forward", "back"]).with_description("Reverse the motor direction").with_category("config"),
        e::enum_("motor_working_mode", access::STATE_SET, ["continuous", "intermittently"]).with_description("Motor operating mode").with_category("config"),
        e::enum_("upper_stroke_limit", access::STATE_SET, ["SET", "RESET"]).with_description("Set or Reset the upper stroke limit").with_category("config"),
        e::enum_("middle_stroke_limit", access::STATE_SET, ["SET", "RESET"]).with_description("Set or Reset the middle stroke limit").with_category("config"),
        e::enum_("lower_stroke_limit", access::STATE_SET, ["SET", "RESET"]).with_description("Set or Reset the lower stroke limit").with_category("config"),
        e::enum_("remote_pairing", access::SET, ["PAIR"]).with_description("Put the motor in remote pairing mode, then press up on the remote").with_category("config"),
    ],

    extend: [
        force_power_source("Mains (single phase)"),
        tuya::base(),
        tuya::datapoints([
            [1, "state", "coverAction"],
            [2, "position", "coverPositionInverted"],
            [3, "position", "coverPositionInverted"],
            [5, "reverse_direction", #{ lookup: #{ "forward": tuya::enum_(0), "back": tuya::enum_(1) } }],
            [7, "work_state", #{ lookup: #{ "opening": tuya::enum_(0), "closing": tuya::enum_(1) } }],
            [12, "motor_fault", "trueFalse1"],
            [101, "remote_pairing", #{ lookup: #{ "PAIR": true } }],
            [103, "upper_stroke_limit", #{ lookup: #{ "SET": true, "RESET": false } }],
            [104, "middle_stroke_limit", #{ lookup: #{ "SET": true, "RESET": false } }],
            [105, "lower_stroke_limit", #{ lookup: #{ "SET": true, "RESET": false } }],
            [106, "motor_working_mode", #{ lookup: #{ "continuous": tuya::enum_(0), "intermittently": tuya::enum_(1) } }],
        ]),
    ],
});
