// IKEA E2123 — SYMFONISK sound remote, gen 2
// Port of the zigbee-herdsman-converters definition (src/devices/ikea.ts, "E2123").

// ikeaMediaCommands()
fn media_commands() {
    let command = |type, action| #{ cluster: "genLevelCtrl", types: [type],
        convert: |msg, meta| {
            if already_processed(msg, meta) { return (); }
            #{ action: action.call(msg.data) }
        } };
    extend(#{
        exposes: [e::action(["track_previous", "track_next", "volume_up", "volume_down", "volume_up_hold", "volume_down_hold"])],
        from_zigbee: [
            command.call("commandMoveWithOnOff", |data| if data.movemode == 1 { "volume_down" } else { "volume_up" }),
            command.call("commandMove", |data| if data.movemode == 1 { "volume_down_hold" } else { "volume_up_hold" }),
            command.call("commandStep", |data| if data.stepmode == 1 { "track_previous" } else { "track_next" }),
        ],
    })
}

device(#{
    zigbee_model: ["SYMFONISK sound remote gen2"],
    model: "E2123",
    vendor: "IKEA",
    description: "SYMFONISK sound remote, gen 2",
    ota: true,

    extend: [
        custom_cluster("tradfriButton", 64640, #{  }, #{ manufacturer_code: 4476, commands: #{ "action1": #{ id: 1, parameters: [#{ "name": "data", "type": 32, "max": 255 }] }, "action2": #{ id: 2, parameters: [#{ "name": "data", "type": 32, "max": 255 }] }, "action3": #{ id: 3, parameters: [#{ "name": "data", "type": 32, "max": 255 }] }, "action4": #{ id: 4, parameters: [#{ "name": "data", "type": 32, "max": 255 }] }, "action6": #{ id: 6, parameters: [#{ "name": "data", "type": 32, "max": 255 }] } } }),
        bind_cluster(#{ cluster: "genPollCtrl", cluster_type: "input" }),
        device_endpoints(#{ endpoints: [["1", 2], ["2", 3]] }),
        identify(#{ is_sleepy: true }),
        commands_on_off(#{ commands: ["toggle"] }),
        media_commands(),
        bind_cluster(#{ cluster: "genLevelCtrl", cluster_type: "output" }),
        ikea::dots_click(#{ endpoint_names: ["1", "2"], dots_prefix: true }),
        battery(#{ voltage: true, voltage_reporting: true }),
    ],
});
