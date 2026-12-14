// HYSYIOT HS206Z — PIR motion and human presence sensor
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "HS206Z").

device(#{
    zigbee_model: ["HS206Z"],
    fingerprint: [
        #{ model_id: "TS0202", manufacturer_name: "_TZD200_rdbronta" },
    ],
    model: "HS206Z",
    vendor: "HYSYIOT",
    description: "PIR motion and human presence sensor",

    exposes: [
        e::occupancy(),
        e::battery().with_description("Remaining battery in %"),
        e::battery_low().with_description("Indicates if the battery is low"),
        e::enum_("battery_state", access::STATE, ["low", "middle", "high"]).with_description("Battery level state: low, middle, or high"),
        e::enum_("pir_sensitivity", access::STATE_SET, ["low", "middle", "high"]).with_description("PIR detection sensitivity"),
        e::numeric("pir_delay", access::STATE_SET).with_unit("s").with_description("PIR occupancy detection delay / keep time").with_value_min(30).with_value_max(120).with_value_step(1),
    ],

    from_zigbee: [fz::ias_occupancy_alarm_1(), fz::ias_occupancy_alarm_1_report(), fz::battery()],

    extend: [
        tuya::base(),
        tuya::datapoints([
            [1, "occupancy", "trueFalse0"],
            [3, "battery_state", #{ lookup: #{ "low": tuya::enum_(0), "middle": tuya::enum_(1), "high": tuya::enum_(2) } }],
            [4, "battery", "raw"],
            [9, "pir_sensitivity", #{ lookup: #{ "low": tuya::enum_(0), "middle": tuya::enum_(1), "high": tuya::enum_(2) } }],
            [12, "pir_delay", "raw"],
        ]),
    ],
});
