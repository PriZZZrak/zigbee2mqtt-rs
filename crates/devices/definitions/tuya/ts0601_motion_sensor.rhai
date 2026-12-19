// Tuya TS0601_motion_sensor — Human presence sensor AIR
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "TS0601_motion_sensor").
// legacy.fz/tz.tuya_motion_sensor in Rhai: the first datapoint of a commandDataResponse.

const O_SENSITIVITY = ["sensitive", "normal", "cautious"];
const V_SENSITIVITY = ["speed_priority", "normal_priority", "accuracy_priority"];
const MODES = ["general_model", "temporaty_stay", "basic_detection", "sensor_test"];

// `lookup[value]` of a lookup keyed 0, 1, ..: `()` (undefined) for another value
fn lookup(names, value) { if type_of(value) == "i64" && value >= 0 && value < names.len() { names[value] } else { () } }

// `{[key]: value}`, without the key when the value is undefined
fn payload(key, value) { let result = #{}; if value != () { result[key] = value; } result }

// `utils.getKey(lookup, value, undefined, Number)` sent as an enum: undefined is 0
fn index_of(names, value) { let i = names.index_of(value); if i < 0 { 0 } else { i } }

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_auin8mzr" },
    ],
    model: "TS0601_motion_sensor",
    vendor: "Tuya",
    description: "Human presence sensor AIR",

    exposes: [
        e::occupancy(),
        e::enum_("o_sensitivity", access::STATE_SET, ["sensitive", "normal", "cautious"]).with_description("O-Sensitivity mode"),
        e::enum_("v_sensitivity", access::STATE_SET, ["speed_priority", "normal_priority", "accuracy_priority"]).with_description("V-Sensitivity mode"),
        e::enum_("led_status", access::STATE_SET, ["ON", "OFF"]).with_description("Led status switch"),
        e::numeric("vacancy_delay", access::STATE_SET).with_unit("sec").with_description("Vacancy delay").with_value_min(0).with_value_max(1000),
        e::numeric("light_on_luminance_prefer", access::STATE_SET).with_description("Light-On luminance prefer").with_value_min(0).with_value_max(10000),
        e::numeric("light_off_luminance_prefer", access::STATE_SET).with_description("Light-Off luminance prefer").with_value_min(0).with_value_max(10000),
        e::enum_("mode", access::STATE_SET, ["general_model", "temporaty_stay", "basic_detection", "sensor_test"]).with_description("Working mode"),
        e::numeric("luminance_level", access::STATE).with_description("Luminance level"),
        e::numeric("reference_luminance", access::STATE).with_description("Reference luminance"),
        e::numeric("vacant_confirm_time", access::STATE).with_description("Vacant confirm time"),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataResponse"],
           convert: |msg, meta| {
               let dp_value = msg.data.dpValues[0];
               let value = tuya::dp_value(dp_value);
               switch dp_value.dp {
                   1 => payload("occupancy", lookup([false, true], value)),
                   106 => #{ reference_luminance: value },
                   102 => payload("o_sensitivity", lookup(global::O_SENSITIVITY, value)),
                   101 => payload("v_sensitivity", lookup(global::V_SENSITIVITY, value)),
                   110 => payload("led_status", lookup(["ON", "OFF"], value)),
                   103 => #{ vacancy_delay: value },
                   107 => #{ light_on_luminance_prefer: value },
                   108 => #{ light_off_luminance_prefer: value },
                   104 => payload("mode", lookup(global::MODES, value)),
                   105 => #{ vacant_confirm_time: value },
                   109 => #{ luminance_level: value },
               }
           } },
    ],
    to_zigbee: [
        #{ key: ["o_sensitivity", "v_sensitivity", "led_status", "vacancy_delay", "light_on_luminance_prefer", "light_off_luminance_prefer", "mode"],
           convert_set: |key, value, meta| {
               switch key {
                   "o_sensitivity" => tuya::send_dp(102, tuya::DP_ENUM, index_of(global::O_SENSITIVITY, value)),
                   "v_sensitivity" => tuya::send_dp(101, tuya::DP_ENUM, index_of(global::V_SENSITIVITY, value)),
                   "led_status" => {
                       if type_of(value) != "string" { throw "value.toLowerCase is not a function"; }
                       // `{on: 0, off: 1}[value.toLowerCase()]`, undefined sent as 0
                       tuya::send_dp(110, tuya::DP_ENUM, if value.to_lower() == "off" { 1 } else { 0 })
                   }
                   "vacancy_delay" => tuya::send_dp(103, tuya::DP_VALUE, value, #{ legacy: true }),
                   "light_on_luminance_prefer" => tuya::send_dp(107, tuya::DP_VALUE, value, #{ legacy: true }),
                   "light_off_luminance_prefer" => tuya::send_dp(108, tuya::DP_VALUE, value, #{ legacy: true }),
                   "mode" => tuya::send_dp(104, tuya::DP_ENUM, index_of(global::MODES, value)),
               }
           } },
    ],
});
