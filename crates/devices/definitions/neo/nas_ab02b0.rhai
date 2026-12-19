// NEO NAS-AB02B0 — Temperature & humidity sensor and alarm
// Port of the zigbee-herdsman-converters definition (src/devices/neo.ts, "NAS-AB02B0").
// legacy.fz/tz.neo_t_h_alarm in Rhai: the first datapoint of a message.

const POWER_TYPES = ["battery_full", "battery_high", "battery_medium", "battery_low", "usb"];
const VOLUMES = ["high", "medium", "low"];

// `Buffer.from([value])` of an enum datapoint (undefined and NaN are 0)
fn enum_byte(value) { if value == () { 0 } else { buffer::from([value]).byte(0) } }

device(#{
    zigbee_model: ["0yu2xgi"],
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_d0yu2xgi" },
    ],
    model: "NAS-AB02B0",
    vendor: "NEO",
    description: "Temperature & humidity sensor and alarm",

    exposes: [
        e::temperature(),
        e::humidity(),
        e::binary("humidity_alarm", access::STATE_SET, true, false),
        e::battery_low(),
        e::binary("temperature_alarm", access::STATE_SET, true, false),
        e::binary("alarm", access::STATE_SET, true, false),
        e::enum_("melody", access::STATE_SET, ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17", "18"]),
        e::numeric("duration", access::STATE_SET).with_unit("s").with_value_min(0).with_value_max(1800),
        e::numeric("temperature_min", access::STATE_SET).with_unit("°C").with_value_min(-20).with_value_max(80),
        e::numeric("temperature_max", access::STATE_SET).with_unit("°C").with_value_min(-20).with_value_max(80),
        e::numeric("humidity_min", access::STATE_SET).with_unit("%").with_value_min(1).with_value_max(100),
        e::numeric("humidity_max", access::STATE_SET).with_unit("%").with_value_min(1).with_value_max(100),
        e::enum_("volume", access::STATE_SET, ["low", "medium", "high"]),
        e::enum_("power_type", access::STATE, ["battery_full", "battery_high", "battery_medium", "battery_low", "usb"]),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataReport", "commandDataResponse"],
           convert: |msg, meta| {
               let dp_value = msg.data.dpValues[0];
               let value = tuya::dp_value(dp_value);
               switch dp_value.dp {
                   104 => #{ alarm: value },
                   113 => #{ temperature_alarm: value },
                   114 => #{ humidity_alarm: value },
                   103 => #{ duration: value },
                   105 => #{ temperature: value / 10.0 },
                   106 => #{ humidity: value },
                   107 => #{ temperature_min: value },
                   108 => #{ temperature_max: value },
                   109 => #{ humidity_min: value },
                   110 => #{ humidity_max: value },
                   101 => {
                       let result = #{ battery_low: value == 3 };
                       if value >= 0 && value < 5 { result.power_type = global::POWER_TYPES[value]; }
                       result
                   }
                   102 => #{ melody: value },
                   116 => if value >= 0 && value < 3 { #{ volume: global::VOLUMES[value] } } else { #{} },
               }
           } },
    ],
    to_zigbee: [
        #{ key: ["alarm", "melody", "volume", "duration", "temperature_max", "temperature_min", "humidity_min", "humidity_max", "temperature_alarm", "humidity_alarm"],
           convert_set: |key, value, meta| {
               switch key {
                   "alarm" => tuya::send_dp(104, tuya::DP_BOOL, value),
                   "melody" => tuya::send_dp(102, tuya::DP_ENUM, enum_byte(js_parse_int(value))),
                   "volume" => tuya::send_dp(116, tuya::DP_ENUM, enum_byte(switch value { "low" => 2, "medium" => 1, "high" => 0, _ => () })),
                   "duration" => tuya::send_dp(103, tuya::DP_VALUE, value, #{ legacy: true }),
                   "temperature_max" => tuya::send_dp(108, tuya::DP_VALUE, value, #{ legacy: true }),
                   "temperature_min" => tuya::send_dp(107, tuya::DP_VALUE, value, #{ legacy: true }),
                   "humidity_max" => tuya::send_dp(110, tuya::DP_VALUE, value, #{ legacy: true }),
                   "humidity_min" => tuya::send_dp(109, tuya::DP_VALUE, value, #{ legacy: true }),
                   "temperature_alarm" => tuya::send_dp(113, tuya::DP_BOOL, value),
                   "humidity_alarm" => tuya::send_dp(114, tuya::DP_BOOL, value),
               }
           } },
    ],

    extend: [
        tuya::base(#{ force_time_updates: true, query_on_configure: true }),
    ],
});
