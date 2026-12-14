// Repenic Ltd. RD-250ZG — Dimmer
// Port of the zigbee-herdsman-converters definition (src/devices/repenic_ltd.ts, "RD-250ZG").

const ACTIONS = [[2, "hold"], [4, "release"], [8, "double"], [16, "triple"]];

fn hour(name) { e::numeric(name, access::SET).with_value_min(0).with_value_max(23) }
fn minute(name) { e::numeric(name, access::SET).with_value_min(0).with_value_max(59) }
fn brightness() { e::numeric("brightness", access::SET).with_value_min(1).with_value_max(100).with_unit("%") }
fn duration() { e::enum_("duration", access::SET, [10, 20, 30]).with_description("Duration in minutes") }

// herdsman's `pattern(..)`: a composite of state, hour, minute and `features`, sent as
// `[state, hour, minute, ...bytes]` with the command of the repenicPrivateE003 cluster
fn pattern(name, command, description, features, to_bytes) {
    let expose = e::composite(name, name, access::SET).with_description(description);
    for feature in [e::binary("state", access::SET, "ON", "OFF"), hour("hour"), minute("minute")] + features {
        expose = expose.with_feature(feature);
    }
    extend(#{
        exposes: [expose],
        to_zigbee: [#{
            key: [name],
            convert_set: |key, value, meta| {
                let bytes = [if value.state == "ON" { 1 } else { 0 }, value.hour, value.minute] + to_bytes.call(value);
                let state = #{};
                state[key] = value;
                #{
                    actions: [zcl::command("repenicPrivateE003", command, #{ pattern: buffer::from(bytes) })],
                    state: state,
                }
            },
        }],
    })
}

device(#{
    zigbee_model: ["RD-250ZG"],
    model: "RD-250ZG",
    vendor: "Repenic Ltd.",
    description: "Dimmer",

    extend: [
        light(#{ effect: false, configure_reporting: true }),
        electricity_meter(),
        numeric(#{ name: "min_brightness", cluster: "genLevelCtrl", attribute: #{ id: 40960, type: 32 }, description: "Minimum brightness (≈1–99%)", value_min: 1, value_max: 99 }),
        numeric(#{ name: "max_brightness", cluster: "genLevelCtrl", attribute: #{ id: 40963, type: 32 }, description: "Maximum brightness (≈1–100%)", value_min: 1, value_max: 100 }),
        numeric(#{ name: "start_brightness", cluster: "genLevelCtrl", attribute: #{ id: 17, type: 32 }, description: "Default brightness at power-on/startup (0-254)", value_min: 0, value_max: 254 }),
        binary(#{ name: "boost", cluster: "genLevelCtrl", attribute: #{ id: 40964, type: 32 }, description: "Boost function", value_on: ["ON", 1], value_off: ["OFF", 0] }),
        enum_lookup(#{ name: "dimming_mode", cluster: "genLevelCtrl", attribute: #{ id: 45056, type: 48 }, description: "Dimming mode", lookup: [["Leading edge", 0], ["Trailing edge", 1]] }),
        numeric(#{ name: "default_move_rate", cluster: "genLevelCtrl", attribute: #{ id: 20, type: 32 }, description: "Default Move Rate", value_min: 1, value_max: 10 }),
        custom_cluster("repenicPrivateE003", 0xe003, #{ "sceneMode": #{ id: 0x0003, type: "enum8", write: true, max: 0xff } }, #{
            commands: #{
                setSleepPattern: #{ id: 0x00, parameters: [#{ name: "pattern", type: "buffer" }] },
                setWakeupPattern: #{ id: 0x01, parameters: [#{ name: "pattern", type: "buffer" }] },
                setNightPattern: #{ id: 0x02, parameters: [#{ name: "pattern", type: "buffer" }] },
            },
        }),
        pattern("sleep_pattern", "setSleepPattern", "Co-sleeping mode", [duration()], |v| [0, v.duration, 0]),
        pattern("wakeup_pattern", "setWakeupPattern", "Sunrise mode", [brightness(), duration()], |v| [(v.brightness * 2.54).floor(), v.duration, 0]),
        pattern("night_pattern", "setNightPattern", "Moonlight mode, ends the next day", [brightness(), hour("end_hour"), minute("end_minute")], |v| [(v.brightness * 2.54).floor(), v.end_hour, v.end_minute]),
        binary(#{ name: "scene_mode", cluster: "repenicPrivateE003", attribute: "sceneMode", description: "Scene mode", value_on: ["ON", 1], value_off: ["OFF", 0] }),
        // presses arrive on cluster 0xe004: the last byte that is an action
        extend(#{
            from_zigbee: [#{ cluster: "57348", types: ["raw"], convert: |msg, meta| {
                let data = msg.data.raw;
                let i = data.len() - 1;
                while i >= 0 {
                    for entry in global::ACTIONS {
                        if data[i] == entry[0] {
                            return #{ action: entry[1] };
                        }
                    }
                    i -= 1;
                }
            } }],
            exposes: [e::action(["hold", "release", "double", "triple"])],
        }),
        // the device's clock: local time in seconds since 1970
        extend(#{ configure: [zcl::write_local_time("genTime", "time", "utc", #{ endpoint: 1, epoch: 1970 })] }),
    ],
});
