// Tuya T3E_mua6ucdj — T3E touch panel with 3 relays and scene buttons
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "T3E_mua6ucdj").

// `scene_switch_<row>_<column>` of datapoint 130 + i
fn scene_switch_name(i) {
    `scene_switch_${i / 4 + 1}_${i % 4 + 1}`
}

// Datapoints 130..141: the reports (first, as the first entry of a datapoint converts it), then
// the writes
fn scene_switches() {
    let entries = [];
    for i in 0..12 {
        let name = scene_switch_name(i);
        entries.push([130 + i, (), #{ from: |v, meta| {
            if type_of(v) != "bool" { return #{}; }
            let result = #{ action: `${name}_${if v { "on" } else { "off" }}` };
            result[name] = if v { "ON" } else { "OFF" };
            result
        } }]);
    }
    for i in 0..12 {
        entries.push([130 + i, scene_switch_name(i), #{ to: |v, meta| {
            if v != "ON" && v != "OFF" { throw "Expected ON or OFF"; }
            v == "ON"
        } }, #{ optimistic: false }]);
    }
    entries
}

// `t3eAction(action)`: datapoint value 0 is the press
fn t3e_action(dp, action) {
    [dp, (), #{ from: |v, meta| if v == 0 { #{ action: action } } else { #{} } }]
}

fn actions() {
    let names = [
        [5, "scene_1"], [6, "scene_2"], [7, "scene_3"], [8, "scene_4"], [9, "scene_5"], [10, "scene_6"],
        [104, "smart_curtain_open"], [105, "smart_curtain_stop"], [106, "smart_curtain_close"],
        [107, "roller_shutter_down"], [108, "roller_shutter_stop"], [109, "roller_shutter_up"],
        [110, "blinds_open"], [111, "blinds_stop"], [112, "blinds_close"],
        [115, "screen_down"], [116, "screen_stop"], [117, "screen_up"],
        [118, "gauze_curtain_open"], [119, "gauze_curtain_stop"], [120, "gauze_curtain_close"],
        [121, "smart_window_open"], [122, "smart_window_stop"], [123, "smart_window_close"],
        [124, "air_conditioner_on"], [125, "air_conditioner_off"], [126, "air_conditioner_cooling"],
        [127, "air_conditioner_heating"],
    ];
    names.map(|n| t3e_action(n[0], n[1]))
}

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_mua6ucdj" },
    ],
    model: "T3E_mua6ucdj",
    vendor: "Tuya",
    description: "T3E touch panel with 3 relays and scene buttons",

    exposes: [
        e::switch_().with_endpoint("l1"),
        e::switch_().with_endpoint("l2"),
        e::switch_().with_endpoint("l3"),
        e::binary("scene_switch_1_1", access::STATE_SET, "ON", "OFF").with_description("Panel scene switch"),
        e::binary("scene_switch_1_2", access::STATE_SET, "ON", "OFF").with_description("Panel scene switch"),
        e::binary("scene_switch_1_3", access::STATE_SET, "ON", "OFF").with_description("Panel scene switch"),
        e::binary("scene_switch_1_4", access::STATE_SET, "ON", "OFF").with_description("Panel scene switch"),
        e::binary("scene_switch_2_1", access::STATE_SET, "ON", "OFF").with_description("Panel scene switch"),
        e::binary("scene_switch_2_2", access::STATE_SET, "ON", "OFF").with_description("Panel scene switch"),
        e::binary("scene_switch_2_3", access::STATE_SET, "ON", "OFF").with_description("Panel scene switch"),
        e::binary("scene_switch_2_4", access::STATE_SET, "ON", "OFF").with_description("Panel scene switch"),
        e::binary("scene_switch_3_1", access::STATE_SET, "ON", "OFF").with_description("Panel scene switch"),
        e::binary("scene_switch_3_2", access::STATE_SET, "ON", "OFF").with_description("Panel scene switch"),
        e::binary("scene_switch_3_3", access::STATE_SET, "ON", "OFF").with_description("Panel scene switch"),
        e::binary("scene_switch_3_4", access::STATE_SET, "ON", "OFF").with_description("Panel scene switch"),
        e::action(["scene_1", "scene_2", "scene_3", "scene_4", "scene_5", "scene_6", "smart_curtain_open", "smart_curtain_stop", "smart_curtain_close", "roller_shutter_down", "roller_shutter_stop", "roller_shutter_up", "blinds_open", "blinds_stop", "blinds_close", "screen_down", "screen_stop", "screen_up", "gauze_curtain_open", "gauze_curtain_stop", "gauze_curtain_close", "smart_window_open", "smart_window_stop", "smart_window_close", "air_conditioner_on", "air_conditioner_off", "air_conditioner_cooling", "air_conditioner_heating", "scene_switch_1_1_on", "scene_switch_1_1_off", "scene_switch_1_2_on", "scene_switch_1_2_off", "scene_switch_1_3_on", "scene_switch_1_3_off", "scene_switch_1_4_on", "scene_switch_1_4_off", "scene_switch_2_1_on", "scene_switch_2_1_off", "scene_switch_2_2_on", "scene_switch_2_2_off", "scene_switch_2_3_on", "scene_switch_2_3_off", "scene_switch_2_4_on", "scene_switch_2_4_off", "scene_switch_3_1_on", "scene_switch_3_1_off", "scene_switch_3_2_on", "scene_switch_3_2_off", "scene_switch_3_3_on", "scene_switch_3_3_off", "scene_switch_3_4_on", "scene_switch_3_4_off"]),
    ],

    extend: [
        tuya::base(),
        tuya::datapoints([
            [24, "state_l1", "onOff"],
            [25, "state_l2", "onOff"],
            [26, "state_l3", "onOff"],
        ] + scene_switches() + actions()),
        device_endpoints(#{ endpoints: [["l1", 1], ["l2", 1], ["l3", 1]] }),
    ],
});
