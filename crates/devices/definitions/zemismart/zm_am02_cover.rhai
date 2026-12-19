// Zemismart ZM-AM02_cover — Zigbee/RF curtain converter
// Port of the zigbee-herdsman-converters definition (src/devices/zemismart.ts, "ZM-AM02_cover").
// legacy.fz/tz.ZMAM02_cover in Rhai: the first datapoint of a message. Like herdsman, datapoint 5
// is the ignored `config` before it could be the motor direction.

// `isCoverInverted(manufacturerName) ? !options.invert_cover : options.invert_cover`
fn inverted(meta) {
    let option = meta.options.invert_cover;
    if tuya::legacy_cover_inverted(meta.device.manufacturer_name) { !js_truthy(option) } else { js_truthy(option) }
}

// `utils.getKey(lookup, value, undefined, Number)` sent as an enum: undefined is 0
fn index_of(names, value) { let i = names.index_of(value); if i < 0 { 0 } else { i } }

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_iossyxra" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_cxu0jkjk" },
    ],
    model: "ZM-AM02_cover",
    vendor: "Zemismart",
    description: "Zigbee/RF curtain converter",

    exposes: [
        e::cover().with_position().set_access("position", access::STATE_SET),
        e::composite("options", "options", access::STATE).with_feature(e::numeric("motor_speed", access::STATE).with_description("Motor speed").with_value_min(0).with_value_max(255)),
        e::enum_("motor_working_mode", access::STATE_SET, ["continuous", "intermittently"]),
        e::numeric("percent_state", access::STATE).with_unit("%").with_value_min(0).with_value_max(100).with_value_step(1),
        e::enum_("mode", access::STATE_SET, ["morning", "night"]),
        e::enum_("motor_direction", access::STATE_SET, ["forward", "back"]),
        e::enum_("border", access::STATE_SET, ["up", "down", "down_delete"]),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataReport", "commandDataResponse"],
           options: [e::invert_cover()],
           convert: |msg, meta| {
               let dp_value = msg.data.dpValues[0];
               let value = tuya::dp_value(dp_value);
               switch dp_value.dp {
                   // started moving to a position (triggered from Zigbee), arrived at it
                   2 | 3 => {
                       let running = dp_value.dp != 3;
                       let position = if inverted(meta) { 100 - (value & 0xff) } else { value & 0xff };
                       if position > 0 && position <= 100 { return #{ running: running, position: position, state: "OPEN" }; }
                       if position == 0 { return #{ running: running, position: position, state: "CLOSE" }; }
                       // not calibrated yet, no position is available
                       #{ running: running }
                   }
                   105 => #{ motor_speed: value },
                   20 => switch value { 0 => #{ motor_working_mode: "continuous" }, 1 => #{ motor_working_mode: "intermittently" } },
                   16 => switch value { 0 => #{ border: "up" }, 1 => #{ border: "down" }, 2 => #{ border: "down_delete" } },
                   4 => switch value { 0 => #{ mode: "morning" }, 1 => #{ mode: "night" } },
               }
           } },
    ],
    to_zigbee: [
        #{ key: ["state", "position", "mode", "motor_direction", "border", "motor_working_mode"],
           options: [e::invert_cover()],
           convert_set: |key, value, meta| {
               switch key {
                   "position" => tuya::tz_legacy_cover_control().convert_set(key, value, meta),
                   "state" => {
                       let enums = tuya::legacy_cover_state_enums(meta.device.manufacturer_name);
                       if type_of(value) != "string" { throw "value.toLowerCase is not a function"; }
                       switch value.to_lower() {
                           "close" => tuya::send_dp(1, tuya::DP_ENUM, enums.close),
                           "open" => tuya::send_dp(1, tuya::DP_ENUM, enums.open),
                           "stop" => tuya::send_dp(1, tuya::DP_ENUM, enums.stop),
                           _ => throw "ZMAM02: Invalid command received",
                       }
                   }
                   "mode" => tuya::send_dp(4, tuya::DP_ENUM, index_of(["morning", "night"], value)),
                   "motor_direction" => tuya::send_dp(5, tuya::DP_ENUM, index_of(["forward", "back"], value)),
                   "border" => tuya::send_dp(16, tuya::DP_ENUM, index_of(["up", "down", "down_delete"], value)),
                   "motor_working_mode" => tuya::send_dp(20, tuya::DP_ENUM, index_of(["continuous", "intermittently"], value)),
               }
           } },
    ],
});
