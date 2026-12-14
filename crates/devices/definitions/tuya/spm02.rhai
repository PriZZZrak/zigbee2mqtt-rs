// Tuya SPM02 — Smart energy monitor for 3P+N system
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "SPM02").

// herdsman's `spm02Thresholds`: datapoint 18 holds every alarm as 4 bytes (id, enabled, value)
fn thresholds() {
    #{
        from: |v, meta| {
            let on_off = |b| if b == 1 { "ON" } else { "OFF" };
            let result = #{};
            let i = 0;
            while i < v.len() {
                let id = v.read_uint8(i);
                let enabled = on_off.call(v.read_uint8(i + 1));
                let val = v.read_uint16_be(i + 2);
                switch id {
                    1 => { result.over_current_alarm = enabled; result.over_current_threshold = val; }
                    2 => { result.unbalanced_load_alarm = enabled; result.unbalanced_load_threshold = val; }
                    3 => { result.over_voltage_alarm = enabled; result.over_voltage_threshold = val; }
                    4 => { result.under_voltage_alarm = enabled; result.under_voltage_threshold = val; }
                    5 => { result.phase_loss_alarm = enabled; }
                    7 => { result.reverse_energy_alarm = enabled; }
                    9 => { result.device_locating = enabled; }
                }
                i += 4;
            }
            result
        },
        to: |v, meta| {
            let pick = |key, fallback| {
                let x = meta.message[key];
                if x == () { x = meta.state[key]; }
                if x == () { fallback } else { x }
            };
            let on_off = |val| if val == "ON" || val == true || val == 1 { 1 } else { 0 };
            let entries = [
                [1, pick.call("over_current_alarm", "ON"), pick.call("over_current_threshold", 60)],
                [2, pick.call("unbalanced_load_alarm", "OFF"), pick.call("unbalanced_load_threshold", 10)],
                [3, pick.call("over_voltage_alarm", "ON"), pick.call("over_voltage_threshold", 253)],
                [4, pick.call("under_voltage_alarm", "OFF"), pick.call("under_voltage_threshold", 180)],
                [5, pick.call("phase_loss_alarm", "ON"), 0],
                [7, pick.call("reverse_energy_alarm", "ON"), 0],
                [9, pick.call("device_locating", "OFF"), 0],
            ];
            let buf = buffer::alloc(28);
            for (entry, n) in entries {
                buf.write_uint8(entry[0], n * 4);
                buf.write_uint8(on_off.call(entry[1]), n * 4 + 1);
                buf.write_uint16_be(entry[2], n * 4 + 2);
            }
            buf
        },
    }
}

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_ves1ycwx" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_ves1ycwx" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_ves1ycwx" },
    ],
    model: "SPM02",
    vendor: "Tuya",
    description: "Smart energy monitor for 3P+N system",

    exposes: [
        e::numeric("voltage_X", access::STATE).with_label("Voltage X").with_unit("V").with_description("Measured electrical potential value (phase X)"),
        e::numeric("voltage_Y", access::STATE).with_label("Voltage Y").with_unit("V").with_description("Measured electrical potential value (phase Y)"),
        e::numeric("voltage_Z", access::STATE).with_label("Voltage Z").with_unit("V").with_description("Measured electrical potential value (phase Z)"),
        e::numeric("power_X", access::STATE).with_label("Power X").with_unit("W").with_description("Instantaneous measured power (phase X)"),
        e::numeric("power_Y", access::STATE).with_label("Power Y").with_unit("W").with_description("Instantaneous measured power (phase Y)"),
        e::numeric("power_Z", access::STATE).with_label("Power Z").with_unit("W").with_description("Instantaneous measured power (phase Z)"),
        e::numeric("current_X", access::STATE).with_label("Current X").with_unit("A").with_description("Instantaneous measured electrical current (phase X)"),
        e::numeric("current_Y", access::STATE).with_label("Current Y").with_unit("A").with_description("Instantaneous measured electrical current (phase Y)"),
        e::numeric("current_Z", access::STATE).with_label("Current Z").with_unit("A").with_description("Instantaneous measured electrical current (phase Z)"),
        e::energy().with_description("Total forward active energy"),
        e::produced_energy().with_description("Total reverse active energy"),
        e::enum_("energy_reset", access::STATE_SET, ["RESET"]).with_description("Set the energy measurements to zero").with_category("config"),
        e::numeric("over_current_threshold", access::STATE_SET).with_unit("A").with_value_min(1).with_value_max(63).with_category("config"),
        e::binary("over_current_alarm", access::STATE_SET, "ON", "OFF").with_category("config"),
        e::numeric("unbalanced_load_threshold", access::STATE_SET).with_unit("%").with_value_min(1).with_value_max(100).with_category("config"),
        e::binary("unbalanced_load_alarm", access::STATE_SET, "ON", "OFF").with_category("config"),
        e::numeric("over_voltage_threshold", access::STATE_SET).with_unit("V").with_value_min(220).with_value_max(280).with_category("config"),
        e::binary("over_voltage_alarm", access::STATE_SET, "ON", "OFF").with_category("config"),
        e::numeric("under_voltage_threshold", access::STATE_SET).with_unit("V").with_value_min(100).with_value_max(220).with_category("config"),
        e::binary("under_voltage_alarm", access::STATE_SET, "ON", "OFF").with_category("config"),
        e::binary("phase_loss_alarm", access::STATE_SET, "ON", "OFF").with_category("config"),
        e::binary("reverse_energy_alarm", access::STATE_SET, "ON", "OFF").with_category("config"),
        e::binary("device_locating", access::STATE_SET, "ON", "OFF").with_category("config"),
        e::list("faults", access::STATE, e::enum_("fault", access::STATE, ["short_circuit", "surge", "overload", "leakage_current", "temperature", "fire", "high_power", "self_test", "over_current", "unbalance", "over_voltage", "under_voltage", "miss_phase", "outage", "magnetism", "credit", "no_balance"])).with_description("List of current faults").with_category("diagnostic"),
    ],

    extend: [
        tuya::base(),
        tuya::datapoints([
            [1, "energy", "divideBy100"],
            [2, "produced_energy", "divideBy100"],
            [6, (), #{ phase_variant2_with_phase: "X" }],
            [7, (), #{ phase_variant2_with_phase: "Y" }],
            [8, (), #{ phase_variant2_with_phase: "Z" }],
            [9, "faults", "circuitBreakerFaults1"],
            [12, "energy_reset", "reset"],
            [18, (), thresholds()],
            [18, "over_current_threshold", thresholds()],
            [18, "over_current_alarm", thresholds()],
            [18, "unbalanced_load_threshold", thresholds()],
            [18, "unbalanced_load_alarm", thresholds()],
            [18, "over_voltage_threshold", thresholds()],
            [18, "over_voltage_alarm", thresholds()],
            [18, "under_voltage_threshold", thresholds()],
            [18, "under_voltage_alarm", thresholds()],
            [18, "phase_loss_alarm", thresholds()],
            [18, "reverse_energy_alarm", thresholds()],
            [18, "device_locating", thresholds()],
        ]),
    ],
});
