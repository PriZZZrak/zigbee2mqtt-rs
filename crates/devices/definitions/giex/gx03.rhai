// GIEX GX03 — GIEX 2-zone watering timer
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "GX03").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_8zizsafo" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_iilebqoo" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_n41i9jyt" },
    ],
    model: "GX03",
    vendor: "GIEX",
    description: "GIEX 2-zone watering timer",
    white_label: [
        #{ vendor: "Nova Digital", model: "ZVL-DUAL", description: "Water Valve with 2 zones", fingerprint: [#{ manufacturer_name: "_TZE284_iilebqoo" }, #{ manufacturer_name: "_TZE284_n41i9jyt" }] },
    ],

    exposes: [
        e::binary("valve_1", access::STATE_SET, "ON", "OFF").with_description("State of the valve 1"),
        e::enum_("state_1", access::STATE, ["Manual", "Auto", "Closed"]).with_description("State of the valve 1"),
        e::numeric("timer_1", access::SET).with_unit("min").with_description("Timer for the valve 1 operation").with_value_min(1).with_value_max(1440).with_value_step(1),
        e::numeric("countdown_1", access::STATE).with_unit("min").with_description("Time remaining for the open valve 1").with_category("diagnostic"),
        e::numeric("last_duration_1", access::STATE).with_unit("s").with_description("Last open duration for the valve 1").with_category("diagnostic"),
        e::binary("valve_2", access::STATE_SET, "ON", "OFF").with_description("State of the valve 2"),
        e::enum_("state_2", access::STATE, ["Manual", "Auto", "Closed"]).with_description("State of the valve 2"),
        e::numeric("timer_2", access::SET).with_unit("min").with_description("Timer for the valve 2 operation").with_value_min(1).with_value_max(1440).with_value_step(1),
        e::numeric("countdown_2", access::STATE).with_unit("min").with_description("Time remaining for the open valve 2").with_category("diagnostic"),
        e::numeric("last_duration_2", access::STATE).with_unit("s").with_description("Last open duration for the valve 2").with_category("diagnostic"),
        e::battery(),
    ],

    extend: [
        tuya::base(#{ query_on_configure: true }),
        tuya::datapoints([
            [1, "valve_1", "onOff"],
            [104, "state_1", #{ from: |v, meta| valve_state(v) }],
            [13, "countdown_1", "countdown"],
            [13, "timer_1", "raw"],
            [25, "last_duration_1", "raw"],
            [2, "valve_2", "onOff"],
            [105, "state_2", #{ from: |v, meta| valve_state(v) }],
            [14, "countdown_2", "countdown"],
            [14, "timer_2", "raw"],
            [26, "last_duration_2", "raw"],
            [59, "battery", "raw"],
        ]),
    ],

    // GX03ValveState also publishes: a first value of both timers (and sends it), which unlocks
    // the user interface, and countdown 0 once a valve is closed
    responders: [#{
        cluster: "manuSpecificTuya",
        types: ["commandDataResponse", "commandDataReport", "commandActiveStatusReport", "commandActiveStatusReportAlt"],
        respond: |msg, meta| {
            let actions = [];
            for entry in msg.data.dpValues {
                if entry.dp != 104 && entry.dp != 105 { continue; }
                if meta.state.timer_1 == () && actions.is_empty() {
                    actions += [
                        zcl::publish_before(#{ timer_1: 5, timer_2: 5 }),
                        tuya::send_dp(13, tuya::DP_VALUE, 5),
                        tuya::send_dp(14, tuya::DP_VALUE, 5),
                    ];
                }
                if tuya::dp_value(entry) == 2 {
                    let countdown = #{};
                    countdown[`countdown_${entry.dp - 103}`] = 0;
                    actions.push(zcl::publish_before(countdown));
                }
            }
            actions
        },
    }],
});

fn valve_state(v) {
    switch v { 0 => "Manual", 1 => "Auto", 2 => "Closed", _ => `Unknown (${js_string(v)})` }
}
