// Tuya TS0601_water_switch — Dual water valve
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "TS0601_water_switch").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_eaet5qt5" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_fhvpaltk" },
    ],
    model: "TS0601_water_switch",
    vendor: "Tuya",
    description: "Dual water valve",
    endpoints: #{ l1: 1, l2: 1 },
    multi_endpoint: true,

    exposes: [
        e::enum_("valve_status", access::STATE, ["manual", "auto", "idle"]).with_description("Valve 1 status (manual, auto, idle)").with_endpoint("l1"),
        e::enum_("valve_status", access::STATE, ["manual", "auto", "idle"]).with_description("Valve 2 status (manual, auto, idle)").with_endpoint("l2"),
        e::switch_().with_description("Valve 1 on/off").with_label("Valve 1").with_endpoint("l1"),
        e::switch_().with_description("Valve 2 on/off").with_label("Valve 2").with_endpoint("l2"),
        e::numeric("countdown", access::STATE_SET).with_unit("min").with_description("Valve 1 countdown in minutes").with_value_min(0).with_value_max(1440).with_endpoint("l1"),
        e::numeric("countdown", access::STATE_SET).with_unit("min").with_description("Valve 2 countdown in minutes").with_value_min(0).with_value_max(1440).with_endpoint("l2"),
        e::numeric("valve_duration", access::STATE).with_unit("s").with_description("Valve 1 irrigation last duration in seconds").with_endpoint("l1"),
        e::numeric("valve_duration", access::STATE).with_unit("s").with_description("Valve 2 irrigation last duration in seconds").with_endpoint("l2"),
        e::battery(),
    ],

    from_zigbee: [fz::battery()],

    extend: [
        tuya::base(),
        tuya::datapoints([
            [1, "state_l1", "onOff"],
            [2, "state_l2", "onOff"],
            [13, "countdown_l1", "raw"],
            [14, "countdown_l2", "raw"],
            [25, "valve_duration_l1", "raw"],
            [26, "valve_duration_l2", "raw"],
            [104, "valve_status_l1", #{ lookup: #{ "manual": 0, "auto": 1, "idle": 2 } }],
            [105, "valve_status_l2", #{ lookup: #{ "manual": 0, "auto": 1, "idle": 2 } }],
            [59, "battery", "raw"],
        ]),
    ],
});
