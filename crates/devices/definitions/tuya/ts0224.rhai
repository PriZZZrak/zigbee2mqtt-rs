// Tuya TS0224 — Smart light & sound siren
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "TS0224").

device(#{
    zigbee_model: ["TS0224"],
    model: "TS0224",
    vendor: "Tuya",
    description: "Smart light & sound siren",

    extend: [
        ias_warning(#{ max_duration: true }),
        extend(#{
            exposes: [
                e::binary("light", access::STATE_SET, "ON", "OFF").with_description("Turn the light of the alarm ON/OFF"),
                e::enum_("volume", access::STATE_SET, ["mute", "low", "medium", "high"]).with_description("Volume of the alarm"),
            ],
            to_zigbee: [#{ key: ["light", "duration", "volume"], convert_set: |key, value, meta| {
                if key == "duration" { return #{ state: #{ duration: value } }; }  // only kept in the state
                assert_string(value, key);
                if key == "light" {
                    let on = value.to_lower() == "on";
                    return #{ actions: [zcl::command("genOnOff", if on { "on" } else { "off" })], state: #{ light: value } };
                }
                // looked up as given: another spelling than the lower case one fails when it is written
                let level = switch value { "mute" => 0, "low" => 10, "medium" => 30, "high" => 50 };
                let volume = value.to_lower();
                if volume !in ["mute", "low", "medium", "high"] {
                    throw `'${volume}' not allowed, choose between: mute,low,medium,high`;
                }
                #{ actions: [zcl::write("ssIasWd", 2, "data24", level)], state: #{ volume: volume } }
            } }],
        }),
    ],
});
