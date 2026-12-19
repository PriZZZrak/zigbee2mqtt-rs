// NEO NAS-AB02B2 — Alarm
// Port of the zigbee-herdsman-converters definition (src/devices/neo.ts, "NAS-AB02B2").
// legacy.fz/tz.neo_alarm in Rhai: the first datapoint of a message.

const VOLUMES = ["low", "medium", "high"];

// `Buffer.from([value])` of an enum datapoint (undefined and NaN are 0)
fn enum_byte(value) { if value == () { 0 } else { buffer::from([value]).byte(0) } }

device(#{
    zigbee_model: ["1blo2bj", "lrfgpny", "q76rtoa9"],
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_t1blo2bj" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_t1blo2bj" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_q76rtoa9" },
    ],
    model: "NAS-AB02B2",
    vendor: "NEO",
    description: "Alarm",

    exposes: [
        e::battery_low(),
        e::binary("alarm", access::STATE_SET, true, false),
        e::enum_("melody", access::STATE_SET, ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17", "18"]),
        e::numeric("duration", access::STATE_SET).with_unit("s").with_value_min(0).with_value_max(1800),
        e::enum_("volume", access::STATE_SET, ["low", "medium", "high"]),
        e::numeric("battpercentage", access::STATE).with_unit("%"),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataReport", "commandDataResponse"],
           convert: |msg, meta| {
               let dp_value = msg.data.dpValues[0];
               let value = tuya::dp_value(dp_value);
               switch dp_value.dp {
                   13 => #{ alarm: value },
                   7 => #{ duration: value },
                   15 => #{ battpercentage: value },
                   21 => #{ melody: value },
                   5 => if value >= 0 && value < 3 { #{ volume: global::VOLUMES[value] } } else { #{} },
               }
           } },
    ],
    to_zigbee: [
        #{ key: ["alarm", "melody", "volume", "duration"],
           convert_set: |key, value, meta| {
               switch key {
                   "alarm" => tuya::send_dp(13, tuya::DP_BOOL, value),
                   "melody" => tuya::send_dp(21, tuya::DP_ENUM, enum_byte(js_parse_int(value))),
                   "volume" => tuya::send_dp(5, tuya::DP_ENUM, enum_byte(switch value { "low" => 0, "medium" => 1, "high" => 2, _ => () })),
                   "duration" => tuya::send_dp(7, tuya::DP_VALUE, value, #{ legacy: true }),
               }
           } },
    ],

    extend: [
        tuya::base(#{ force_time_updates: true, query_on_configure: true }),
    ],
});
