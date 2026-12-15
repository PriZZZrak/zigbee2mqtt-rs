// EGLO 99099 — 3 groups remote controller
// Port of the zigbee-herdsman-converters definition (src/devices/eglo.ts, "99099").
//
// The remote sends a spurious `on` after most other buttons: `eglo99099_command_on` drops an
// `on` within 500 ms of another action (its time kept per endpoint). Every action carries
// `action_group: groupID - 32777`. `awox_colors` / `awox_refreshColored` (src/devices/awox.ts),
// which the wrappers call, are inlined.

fn group(msg) {
    msg.group_id - 32777
}

fn mark(msg, meta) {
    store_put(meta, "last_non_on_action_" + msg.endpoint, date_now());
}

// `setActionGroup(result, msg.groupID)`
fn with_group(result, msg) {
    if result != () {
        result.action_group = group(msg);
    }
    result
}

fn wrap(cluster, types, inner, marks) {
    #{
        cluster: cluster,
        types: types,
        convert: |msg, meta| {
            if marks {
                mark(msg, meta);
            }
            with_group(inner.convert(msg, meta), msg)
        },
    }
}

fn awox_colors(msg) {
    let b = msg.data.raw;
    let common = b[0] == 17 && b[2] == 48 && b[3] == 0 && b[5] == 8 && b[6] == 0;
    if !common {
        return ();
    }
    let color = switch b[4] {
        255 | 254 => "red",
        42 | 41 => "yellow",
        85 | 84 => "green",
        170 | 169 => "blue",
        _ => (),
    };
    if color != () { #{ action: color } } else { () }
}

device(#{
    zigbee_model: ["ERCU_3groups_Zm"],
    model: "99099",
    vendor: "EGLO",
    description: "3 groups remote controller",

    exposes: [
        e::action([
            "on", "off", "red", "red_long", "refresh", "refresh_long", "refresh_colored",
            "refresh_colored_long", "blue", "blue_long", "green", "green_long",
            "brightness_step_up", "brightness_step_down", "brightness_move_to_level",
            "color_temperature_step_up", "color_temperature_step_down",
            "color_temperature_move", "recall_1", "recall_1_long", "recall_2", "recall_2_long",
        ]),
        e::numeric("action_group", access::STATE),
        e::numeric("action_level", access::STATE),
        e::numeric("action_color_temperature", access::STATE),
    ],

    from_zigbee: [
        // eglo99099_command_on
        #{
            cluster: "genOnOff",
            types: ["commandOn"],
            convert: |msg, meta| {
                let last = store_get(meta, "last_non_on_action_" + msg.endpoint, 0);
                if date_now() - last < 500 {
                    return ();
                }
                #{ action: "on", action_group: group(msg) }
            },
        },
        // eglo99099_awox_colors
        #{
            cluster: "lightingColorCtrl",
            types: ["raw"],
            convert: |msg, meta| {
                let result = awox_colors(msg);
                if result != () {
                    mark(msg, meta);
                }
                with_group(result, msg)
            },
        },
        // eglo99099_awox_refresh
        #{
            cluster: "genLevelCtrl",
            types: ["raw"],
            convert: |msg, meta| {
                let b = msg.data.raw;
                let refresh = b[0] == 17 && b[2] == 16 && (b[3] == 1 || b[3] == 0) && b[4] == 1;
                let refresh_long = b[0] == 17 && b[2] == 16 && b[3] == 1 && b[4] == 2;
                if refresh {
                    mark(msg, meta);
                    return #{ action: "refresh", action_group: group(msg) };
                }
                if refresh_long {
                    mark(msg, meta);
                    return #{ action: "refresh_long", action_group: group(msg) };
                }
            },
        },
        // eglo99099_awox_refresh_colored
        #{
            cluster: "lightingColorCtrl",
            types: ["commandMoveHue"],
            convert: |msg, meta| {
                if msg.data.movemode == 1 && msg.data.rate == 12 {
                    mark(msg, meta);
                    return #{ action: "refresh_colored", action_group: group(msg) };
                }
            },
        },
        wrap("genOnOff", ["commandOff"], fz::command_off(), false),
        wrap("genLevelCtrl", ["commandStep", "commandStepWithOnOff"], fz::command_step(), false),
        // adds brightness_move_to_level (a long press on the brightness buttons)
        wrap("genLevelCtrl", ["commandMoveToLevel", "commandMoveToLevelWithOnOff"], fz::command_move_to_level(), false),
        wrap("lightingColorCtrl", ["commandMoveToColorTemp"], fz::command_move_to_color_temp(), true),
        wrap("genScenes", ["commandRecall"], fz::command_recall(), false),
        // eglo99099_color_temp_step: the remote's step direction is inverted
        #{
            cluster: "lightingColorCtrl",
            types: ["commandStepColorTemp"],
            convert: |msg, meta| {
                mark(msg, meta);
                let direction = if msg.data.stepmode == 1 { "down" } else { "up" };
                #{
                    action: `color_temperature_step_${direction}`,
                    action_color_temperature_delta: msg.data.stepsize,
                    action_group: group(msg),
                }
            },
        },
        // eglo99099_color_long_press: a long press on the color buttons
        #{
            cluster: "lightingColorCtrl",
            types: ["commandMoveToHueAndSaturation"],
            convert: |msg, meta| {
                mark(msg, meta);
                let color = switch msg.data.hue {
                    254 | 255 => "red",
                    84 | 85 => "green",
                    169 | 170 => "blue",
                    _ => (),
                };
                if color != () {
                    return #{ action: `${color}_long`, action_group: group(msg) };
                }
            },
        },
        // eglo99099_refresh_colored_button
        #{
            cluster: "lightingColorCtrl",
            types: ["commandEnhancedMoveHue"],
            convert: |msg, meta| {
                mark(msg, meta);
                let action = if msg.data.movemode == 1 { "refresh_colored" } else { "refresh_colored_long" };
                #{ action: action, action_group: group(msg) }
            },
        },
        // eglo99099_recall_long_press: a long press on the recall buttons is a store
        #{
            cluster: "genScenes",
            types: ["commandStore"],
            convert: |msg, meta| {
                let scene = msg.data.sceneid;
                if scene == 1 || scene == 2 {
                    return #{ action: `recall_${scene}_long`, action_group: group(msg) };
                }
            },
        },
    ],
});
