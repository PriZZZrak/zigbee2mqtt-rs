// NEO NAS-PD07 — Motion, temperature & humidity sensor
// Port of the zigbee-herdsman-converters definition (src/devices/neo.ts, "NAS-PD07").
// legacy.fz/tz.neo_nas_pd07 in Rhai: the first datapoint of a message.

const POWER_TYPES = ["battery_full", "battery_high", "battery_medium", "battery_low", "usb"];
const ALARMS = ["over_temperature", "over_humidity", "below_min_temperature", "below_min_humdity", "off"];

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_7hfcudw5" },
    ],
    model: "NAS-PD07",
    vendor: "NEO",
    description: "Motion, temperature & humidity sensor",

    exposes: [
        e::occupancy(),
        e::humidity(),
        e::temperature(),
        e::tamper(),
        e::battery_low(),
        e::enum_("power_type", access::STATE, ["battery_full", "battery_high", "battery_medium", "battery_low", "usb"]),
        e::enum_("alarm", access::STATE, ["over_temperature", "over_humidity", "below_min_temperature", "below_min_humdity", "off"]).with_description("Temperature/humidity alarm status"),
        e::numeric("temperature_min", access::STATE_SET).with_unit("°C").with_value_min(-20).with_value_max(80),
        e::numeric("temperature_max", access::STATE_SET).with_unit("°C").with_value_min(-20).with_value_max(80),
        e::binary("temperature_scale", access::STATE_SET, "\u00b0C", "\u00b0F").with_description("Temperature scale (°F/°C)"),
        e::numeric("humidity_min", access::STATE_SET).with_unit("%").with_value_min(1).with_value_max(100),
        e::numeric("humidity_max", access::STATE_SET).with_unit("%").with_value_min(1).with_value_max(100),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataReport", "commandDataResponse"],
           convert: |msg, meta| {
               let dp_value = msg.data.dpValues[0];
               let value = tuya::dp_value(dp_value);
               switch dp_value.dp {
                   101 => #{ occupancy: value > 0 },
                   102 => {
                       let result = #{ battery_low: value == 3 };
                       if value >= 0 && value < 5 { result.power_type = global::POWER_TYPES[value]; }
                       result
                   }
                   103 => #{ tamper: value > 0 },
                   104 => #{ temperature: value / 10.0 },
                   105 => #{ humidity: value },
                   107 => #{ temperature_min: value },
                   108 => #{ temperature_max: value },
                   109 => #{ humidity_min: value },
                   110 => #{ humidity_max: value },
                   106 => #{ temperature_scale: if js_truthy(value) { "°C" } else { "°F" } },
                   111 => #{ unknown_111: if js_truthy(value) { "ON" } else { "OFF" } },
                   112 => #{ unknown_112: if js_truthy(value) { "ON" } else { "OFF" } },
                   113 => if value >= 0 && value < 5 { #{ alarm: global::ALARMS[value] } } else { #{} },
               }
           } },
    ],
    to_zigbee: [
        #{ key: ["temperature_max", "temperature_min", "humidity_max", "humidity_min", "temperature_scale", "unknown_111", "unknown_112"],
           convert_set: |key, value, meta| {
               switch key {
                   "temperature_max" => tuya::send_dp(108, tuya::DP_VALUE, value, #{ legacy: true }),
                   "temperature_min" => tuya::send_dp(107, tuya::DP_VALUE, value, #{ legacy: true }),
                   "humidity_max" => tuya::send_dp(110, tuya::DP_VALUE, value, #{ legacy: true }),
                   "humidity_min" => tuya::send_dp(109, tuya::DP_VALUE, value, #{ legacy: true }),
                   "temperature_scale" => tuya::send_dp(106, tuya::DP_BOOL, value == "°C"),
                   "unknown_111" => tuya::send_dp(111, tuya::DP_BOOL, value == "ON"),
                   "unknown_112" => tuya::send_dp(112, tuya::DP_BOOL, value == "ON"),
               }
           } },
    ],

    extend: [
        tuya::base(),
    ],
});
