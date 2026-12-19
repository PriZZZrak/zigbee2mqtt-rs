// Moes ZTS-EUR-C — Zigbee + RF curtain switch
// Port of the zigbee-herdsman-converters definition (src/devices/moes.ts, "ZTS-EUR-C").
// legacy.fz/tz.moes_cover in Rhai: the first datapoint of a message.

// `!isCoverInverted(manufacturerName) ? !options.invert_cover : options.invert_cover`
fn inverted(meta) {
    let option = js_truthy(meta.options.invert_cover);
    if tuya::legacy_cover_inverted(meta.device.manufacturer_name) { option } else { !option }
}

fn upper(value) {
    if type_of(value) != "string" { throw "value.toUpperCase is not a function"; }
    value.to_upper()
}

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_nhyj64w2" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_127x7wnl" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_5slehgeo" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_5slehgeo" },
    ],
    model: "ZTS-EUR-C",
    vendor: "Moes",
    description: "Zigbee + RF curtain switch",

    exposes: [
        e::cover().with_position().set_access("position", access::STATE_SET),
        e::enum_("backlight", access::STATE_SET, ["OFF", "ON"]),
        e::enum_("calibration", access::STATE_SET, ["OFF", "ON"]),
        e::enum_("motor_reversal", access::STATE_SET, ["OFF", "ON"]),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataResponse", "commandDataReport"],
           options: [e::invert_cover()],
           convert: |msg, meta| {
               let dp_value = msg.data.dpValues[0];
               let value = tuya::dp_value(dp_value);
               switch dp_value.dp {
                   2 => {
                       // https://github.com/Koenkk/zigbee-herdsman-converters/pull/11408
                       let fixed = if value >= 100 && value <= 127 { 100 } else if value > 127 || value < 0 { 0 } else { value };
                       #{ position: if inverted(meta) { 100 - fixed } else { fixed } }
                   }
                   1 => switch value {
                       0 => #{ state: "OPEN", running: true },
                       1 => #{ state: "STOP", running: false },
                       2 => #{ state: "CLOSE", running: true },
                       _ => #{},
                   },
                   7 => #{ backlight: if js_truthy(value) { "ON" } else { "OFF" } },
                   3 => switch value { 0 => #{ calibration: "ON" }, 1 => #{ calibration: "OFF" }, _ => #{} },
                   8 => switch value { 0 => #{ motor_reversal: "OFF" }, 1 => #{ motor_reversal: "ON" }, _ => #{} },
               }
           } },
    ],
    to_zigbee: [
        #{ key: ["backlight", "calibration", "motor_reversal", "state", "position"],
           options: [e::invert_cover()],
           convert_set: |key, value, meta| {
               switch key {
                   "position" => {
                       // out of range: nothing is sent
                       if !(value >= 0 && value <= 100) { return #{}; }
                       let position = if inverted(meta) { 100 - value } else { value };
                       #{ actions: [tuya::send_dp(2, tuya::DP_VALUE, position, #{ legacy: true })], state: #{ position: value } }
                   }
                   // `{OPEN: 0, STOP: 1, CLOSE: 2}[value.toUpperCase()]`, undefined sent as 0
                   "state" => tuya::send_dp(1, tuya::DP_ENUM, switch upper(value) { "STOP" => 1, "CLOSE" => 2, _ => 0 }),
                   "backlight" => #{ actions: [tuya::send_dp(7, tuya::DP_BOOL, upper(value) == "ON")], state: #{ backlight: value } },
                   "calibration" => tuya::send_dp(3, tuya::DP_ENUM, if upper(value) == "ON" { 0 } else { 1 }),
                   "motor_reversal" => #{ actions: [tuya::send_dp(8, tuya::DP_ENUM, if upper(value) == "ON" { 1 } else { 0 })], state: #{ motor_reversal: value } },
               }
           } },
    ],

    extend: [
        tuya::base(#{ force_time_updates: true }),
    ],
});
