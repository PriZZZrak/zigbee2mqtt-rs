// Tuya MIR-HE200-TY — Human presence sensor with fall function
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "MIR-HE200-TY").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_lu01t0zl" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_vrfecyku" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_ypprdwsl" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_jkbljri7" },
    ],
    model: "MIR-HE200-TY",
    vendor: "Tuya",
    description: "Human presence sensor with fall function",

    exposes: [
        e::illuminance(),
        e::binary("presence", access::STATE, true, false).with_description("Indicates whether the device detected presence"),
        e::occupancy(),
        e::numeric("motion_speed", access::STATE).with_description("Speed of movement"),
        e::enum_("motion_direction", access::STATE, ["standing_still", "moving_forward", "moving_backward"]).with_description("direction of movement from the point of view of the radar"),
        e::numeric("radar_sensitivity", access::STATE_SET).with_description("Sensitivity of the radar").with_value_min(0).with_value_max(10).with_value_step(1),
        e::enum_("radar_scene", access::STATE_SET, ["default", "area", "toilet", "bedroom", "parlour", "office", "hotel"]).with_description("Presets for sensitivity for presence and movement"),
        e::enum_("tumble_switch", access::STATE_SET, ["ON", "OFF"]).with_description("Tumble status switch"),
        e::numeric("fall_sensitivity", access::STATE_SET).with_description("Fall sensitivity of the radar").with_value_min(1).with_value_max(10).with_value_step(1),
        e::numeric("tumble_alarm_time", access::STATE_SET).with_unit("min").with_description("Tumble alarm time").with_value_min(1).with_value_max(5).with_value_step(1),
        e::enum_("fall_down_status", access::STATE, ["none", "maybe_fall", "fall"]).with_description("Fall down status"),
        e::text("static_dwell_alarm", access::STATE).with_description("Static dwell alarm"),
    ],

    extend: [
        tuya::base(),
        tuya::datapoints([
            [1, "presence", "trueFalse1"],
            [2, "radar_sensitivity", "raw"],
            [102, "occupancy", "trueFalse1"],
            [12, "illuminance", "raw"],
            [103, "illuminance", "raw"],
            [105, "tumble_switch", "plus1"],
            [106, "tumble_alarm_time", "raw"],
            [112, "radar_scene", #{ lookup: #{ "default": 0, "area": 1, "toilet": 2, "bedroom": 3, "parlour": 4, "office": 5, "hotel": 6 } }],
            [114, "motion_direction", #{ lookup: #{ "standing_still": 0, "moving_forward": 1, "moving_backward": 2 } }],
            [115, "motion_speed", "raw"],
            [116, "fall_down_status", #{ lookup: #{ "none": 0, "maybe_fall": 1, "fall": 2 } }],
            [117, "static_dwell_alarm", "raw"],
            [118, "fall_sensitivity", "raw"],
            [104, (), ()],
            [107, (), ()],
            [108, (), ()],
            [109, (), ()],
            [110, (), ()],
            [111, (), ()],
        ]),
    ],

    configure: [
        tuya::send_dp(105, tuya::DP_ENUM, 0),  // trsfTumbleSwitch
    ],
});
