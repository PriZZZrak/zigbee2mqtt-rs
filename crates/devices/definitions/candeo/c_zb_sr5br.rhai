// Candeo C-ZB-SR5BR — Zigbee scene switch remote - 5 button rotary
// Port of the zigbee-herdsman-converters definition (src/devices/candeo.ts, "C-ZB-SR5BR").
//
// `rotary_remote_control` publishes each action of a message on its own (`publish`), so it is
// a responder here: `zcl::publish_before` publishes in the same order before the message's
// (empty) payload. The ring's last direction and event are kept per endpoint; a rotation is
// published only after the first `stopped` event, as in herdsman.

fn button_actions(msg) {
    let button = switch msg.data.field3 {
        1 => "button_1_",
        2 => "button_2_",
        4 => "button_3_",
        8 => "button_4_",
        16 => "centre_button_",
        _ => (),
    };
    let action = switch msg.data.field4 {
        1 => "click",
        2 => "double_click",
        3 => "hold",
        4 => "release",
        _ => (),
    };
    if button != () && action != () { [button + action] } else { [] }
}

fn ring_actions(msg, meta) {
    let actions = [];
    let endpoint = msg.endpoint;
    let ring_action = msg.data.field3;
    if ring_action == 2 {
        let previous_direction = store_get(meta, "previous_direction_" + endpoint);
        if previous_direction != () {
            actions.push(`stopped_${previous_direction}`);
        }
        store_put(meta, "previous_rotation_event_" + endpoint, "stopped_");
    } else if ring_action == 1 || ring_action == 3 {
        let direction = switch msg.data.field2 {
            1 => "rotating_right",
            2 => "rotating_left",
            _ => (),
        };
        if direction != () {
            let previous = store_get(meta, "previous_rotation_event_" + endpoint);
            if previous != () {
                let clicks = msg.data.field4;
                if previous == "stopped_" {
                    actions.push(`started_${direction}`);
                    store_put(meta, "previous_rotation_event_" + endpoint, "started_");
                    if clicks > 1 {
                        for i in 1..clicks {
                            actions.push(`continued_${direction}`);
                        }
                        store_put(meta, "previous_rotation_event_" + endpoint, "continued_");
                    }
                } else if previous == "started_" || previous == "continued_" {
                    actions.push(`continued_${direction}`);
                    if clicks > 1 {
                        for i in 1..clicks {
                            actions.push(`continued_${direction}`);
                        }
                    }
                    store_put(meta, "previous_rotation_event_" + endpoint, "continued_");
                }
            }
            store_put(meta, "previous_direction_" + endpoint, direction);
        }
    }
    actions
}

device(#{
    fingerprint: [#{ model_id: "C-ZB-SR5BR", manufacturer_name: "Candeo" }],
    model: "C-ZB-SR5BR",
    vendor: "Candeo",
    description: "Zigbee scene switch remote - 5 button rotary",

    extend: [
        battery(),
        custom_cluster("candeoRotaryRemoteControl", 0xff03, #{}, #{
            commands: #{
                "rotaryRemoteControl": #{ id: 1, parameters: [
                    #{ name: "field1", type: 0x20, max: 0xff },
                    #{ name: "field2", type: 0x20, max: 0xff },
                    #{ name: "field3", type: 0x20, max: 0xff },
                    #{ name: "field4", type: 0x20, max: 0xff },
                ] },
            },
        }),
    ],

    exposes: [
        e::action([
            "button_1_click", "button_1_double_click", "button_1_hold", "button_1_release",
            "button_2_click", "button_2_double_click", "button_2_hold", "button_2_release",
            "button_3_click", "button_3_double_click", "button_3_hold", "button_3_release",
            "button_4_click", "button_4_double_click", "button_4_hold", "button_4_release",
            "centre_button_click", "centre_button_double_click", "centre_button_hold", "centre_button_release",
            "started_rotating_left", "continued_rotating_left", "stopped_rotating_left",
            "started_rotating_right", "continued_rotating_right", "stopped_rotating_right",
        ]),
    ],

    responders: [#{
        cluster: "candeoRotaryRemoteControl",
        types: ["commandRotaryRemoteControl"],
        respond: |msg, meta| {
            if already_processed(msg, meta) {
                return [];
            }
            let actions = switch msg.data.field1 {
                1 => button_actions(msg),
                3 => ring_actions(msg, meta),
                _ => [],
            };
            actions.map(|action| {
                let payload = #{ action: action };
                add_action_group(payload, msg);
                zcl::publish_before(payload)
            })
        },
    }],

    configure: [zcl::bind("candeoRotaryRemoteControl", #{ endpoint: 1 })],
});
