// JAVIS JS-MC-SENSOR-ZB — Microwave sensor
// Port of the zigbee-herdsman-converters definition (src/devices/javis.ts, "JS-MC-SENSOR-ZB").
// legacy.fz/tz.javis_microwave_sensor in Rhai: the first datapoint of a message; _TZE200_kagkgk0i
// uses other datapoints for its settings.

const STATES = ["no_motion", "big_motion", "minor_motion", "breathing", "abnormal_state", "initializing", "initialization_completed"];

fn kagkgk0i(meta) { meta.device.manufacturer_name == "_TZE200_kagkgk0i" }

// `sendDataPointRaw(entity, dp, Buffer.from([value]))`
fn send_byte(dp, value) { tuya::send_dp(dp, tuya::DP_RAW, buffer::from([value])) }

device(#{
    zigbee_model: ["JAVISSENSOR"],
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_lgstepha" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_kagkgk0i" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_i0b1dbqu" },
    ],
    model: "JS-MC-SENSOR-ZB",
    vendor: "JAVIS",
    description: "Microwave sensor",

    exposes: [
        e::occupancy(),
        e::illuminance(),
        e::binary("led_enable", access::STATE_SET, true, false).with_description("Enabled LED"),
        e::enum_("keep_time", access::STATE_SET, ["0", "1", "2", "3", "4", "5", "6", "7"]).with_description("PIR keep time 0:5s|1:30s|2:60s|3:180s|4:300s|5:600s|6:1200s|7:1800s"),
        e::enum_("sensitivity", access::STATE_SET, ["25", "50", "75", "100"]),
        e::numeric("illuminance_calibration", access::STATE_SET).with_description("Illuminance calibration").with_value_min(-10000).with_value_max(10000),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataReport", "commandDataResponse"],
           convert: |msg, meta| {
               let dp_value = msg.data.dpValues[0];
               let value = tuya::dp_value(dp_value);
               switch dp_value.dp {
                   1 => {
                       let result = #{ occupancy: value > 0 && value < 5 };
                       // `lookup[value]`: left out when undefined
                       if value >= 0 && value < global::STATES.len() { result.states = global::STATES[value]; }
                       result
                   }
                   2 => #{ sensitivity: value },
                   101 => #{ illuminance: value },
                   102 => if kagkgk0i(meta) { #{ illuminance_calibration: value } } else { #{ keep_time: value } },
                   103 => #{ led_enable: value == 1 },
                   104 => #{ illuminance: value },
                   105 => #{ illuminance_calibration: value },
                   106 => if kagkgk0i(meta) { #{ keep_time: value } },
                   107 => if kagkgk0i(meta) { #{ led_enable: value == 1 } },
               }
           } },
    ],
    to_zigbee: [
        #{ key: ["illuminance_calibration", "led_enable", "sensitivity", "keep_time"],
           convert_set: |key, value, meta| {
               let k = kagkgk0i(meta);
               switch key {
                   "illuminance_calibration" => send_byte(if k { 102 } else { 105 }, value),
                   "led_enable" => send_byte(if k { 107 } else { 103 }, if js_truthy(value) { 1 } else { 0 }),
                   "sensitivity" => send_byte(2, value),
                   "keep_time" => send_byte(if k { 106 } else { 102 }, value),
               }
           } },
    ],
});
