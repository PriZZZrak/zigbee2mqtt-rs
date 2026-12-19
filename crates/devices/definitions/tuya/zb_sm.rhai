// Tuya ZB-Sm — Tubular motor
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "ZB-Sm").
// legacy.fz/tz.zb_sm_cover in Rhai: every datapoint of a message. Like herdsman, positions are
// inverted unless the state has `invert_cover` (`meta.state ? !meta.state.invert_cover : false`).

const MOTOR_TYPES = ["", "AM0/6-28R-Sm", "AM0/10-19R-Sm", "AM1/10-13R-Sm", "AM1/20-13R-Sm", "AM1/30-13R-Sm"];

// `result[key] = lookup[value]`, called as `result.set_lookup(..)`: undefined (left out) for
// another value
fn set_lookup(key, names, value) {
    if type_of(value) == "i64" && value >= 0 && value < names.len() { this[key] = names[value]; } else { this.remove(key); }
}

// `{SET: 0, CLEAR: 1}[value]` sent as an enum: undefined is 0
fn limit(value) { if value == "CLEAR" { 1 } else { 0 } }

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_zyrdrmno" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_osmxri8y" },
    ],
    model: "ZB-Sm",
    vendor: "Tuya",
    description: "Tubular motor",

    exposes: [
        e::cover().with_position().set_access("position", access::STATE_SET),
        e::enum_("goto_positon", access::SET, ["25", "50", "75", "FAVORITE"]),
        e::enum_("motor_state", access::STATE, ["opening", "closing", "stopped"]).with_description("Current motor movement status").with_category("diagnostic"),
        e::numeric("active_power", access::STATE).with_unit("mWt").with_description("Active power"),
        e::numeric("cycle_count", access::STATE).with_description("Cycle count"),
        e::numeric("cycle_time", access::STATE).with_unit("ms").with_description("Cycle time"),
        e::enum_("top_limit", access::STATE_SET, ["SET", "CLEAR"]).with_description("Setup or clear top limit"),
        e::enum_("bottom_limit", access::STATE_SET, ["SET", "CLEAR"]).with_description("Setup or clear bottom limit"),
        e::numeric("favorite_position", access::STATE_SET).with_description("Favorite position of this cover").with_value_min(0).with_value_max(100),
        e::binary("reverse_direction", access::STATE_SET, true, false).with_description("Inverts the cover direction"),
        e::text("motor_type", access::STATE),
        e::enum_("report", access::SET, [""]),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataReport", "commandDataResponse"],
           convert: |msg, meta| {
               let result = #{};
               for dp_value in msg.data.dpValues {
                   let value = tuya::dp_value(dp_value);
                   switch dp_value.dp {
                       // started moving to a position (triggered from Zigbee), arrived at it
                       2 | 3 => {
                           let invert = !js_truthy(meta.state.invert_cover);
                           let position = if invert { 100 - (value & 0xff) } else { value & 0xff };
                           if position > 0 && position <= 100 {
                               result.position = position;
                               result.state = "OPEN";
                           } else if position == 0 {
                               result.position = position;
                               result.state = "CLOSE";
                           }
                       }
                       1 => result.set_lookup("state", ["OPEN", "STOP", "CLOSE"], value),
                       5 => result.reverse_direction = value == 1,
                       10 => result.cycle_time = value,
                       101 => result.set_lookup("motor_type", global::MOTOR_TYPES, value),
                       102 => result.cycle_count = value,
                       103 => result.set_lookup("bottom_limit", ["SET", "CLEAR"], value),
                       104 => result.set_lookup("top_limit", ["SET", "CLEAR"], value),
                       109 => result.active_power = value,
                       115 => result.favorite_position = if value != 101 { value } else { () },
                       // 116: report confirmation
                       121 => { result.set_lookup("motor_state", ["opening", "stopped", "closing"], value); result.running = value != 1; }
                   }
               }
               result
           } },
    ],
    to_zigbee: [
        #{ key: ["state", "position", "reverse_direction", "top_limit", "bottom_limit", "favorite_position", "goto_positon", "report"],
           convert_set: |key, value, meta| {
               switch key {
                   "position" => {
                       let invert = !js_truthy(meta.state.invert_cover);
                       let position = if invert { 100 - value } else { value };
                       if !(position >= 0 && position <= 100) { throw "Tuya_cover_control: Curtain motor position is out of range"; }
                       tuya::send_dp(2, tuya::DP_VALUE, position, #{ legacy: true })
                   }
                   "state" => tuya::tz_legacy_cover_control().convert_set(key, value, meta),
                   "reverse_direction" => tuya::send_dp(5, tuya::DP_ENUM, if js_truthy(value) { 1 } else { 0 }),
                   "top_limit" => tuya::send_dp(104, tuya::DP_ENUM, limit(value)),
                   "bottom_limit" => tuya::send_dp(103, tuya::DP_ENUM, limit(value)),
                   "favorite_position" => tuya::send_dp(115, tuya::DP_VALUE, value, #{ legacy: true }),
                   "goto_positon" => {
                       let position = if value == "FAVORITE" { meta.state.favorite_position } else { js_parse_int(value) };
                       tuya::tz_legacy_cover_control().convert_set("position", position, meta)
                   }
                   "report" => tuya::send_dp(116, tuya::DP_BOOL, false),
               }
           } },
    ],

    extend: [
        tuya::base(),
    ],
});
