// Tuya TS0601_lqhqj73n — Outdoor roller blind motor
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "TS0601_lqhqj73n").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_lqhqj73n" },
    ],
    model: "TS0601_lqhqj73n",
    vendor: "Tuya",
    description: "Outdoor roller blind motor",

    exposes: [
        e::cover().with_position().set_access("position", access::STATE_SET),
        e::enum_("motor_direction", access::STATE_SET, ["normal", "reversed"]).with_description("Motor rotation direction").with_category("config"),
        e::enum_("motor_state", access::STATE, ["opening", "closing"]).with_description("Current motor activity"),
        e::binary("motor_fault", access::STATE, true, false).with_description("Motor fault"),
        e::battery(),
        e::enum_("obstacle_sensitivity", access::STATE_SET, ["off", "high", "medium", "low"]),
    ],

    extend: [
        tuya::base(),
        tuya::datapoints([
            [1, "state", "coverAction"],
            [2, "position", "coverPositionInverted"],
            [3, "position", "coverPositionInverted"],
            [5, "motor_direction", "tubularMotorDirection"],
            [7, "motor_state", #{ lookup: #{ "opening": tuya::enum_(0), "closing": tuya::enum_(1) } }],
            [12, "motor_fault", #{ from: |v, meta| {
                // `(Number(v) & 1) === 1` (NaN & 1 is 0)
                let n = js_number(v);
                n == n && (n.to_int() & 1) == 1
            } }],
            [13, "battery", "raw"],
            [104, "obstacle_sensitivity", #{ lookup: #{ "off": tuya::enum_(0), "high": tuya::enum_(1), "medium": tuya::enum_(2), "low": tuya::enum_(3) } }],
        ]),
    ],
});
