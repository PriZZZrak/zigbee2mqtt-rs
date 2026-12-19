// IKEA extends of lib/ikea.ts that are plain data or self-contained converters. Scripts use
// them with `import "local";` as `local::gen_scenes_cluster()`.

// addIkeaGenScenesCluster(): the arrow commands IKEA remotes send on genScenes
fn gen_scenes_cluster() {
    custom_cluster("genScenes", 0x0005, #{}, #{
        commands: #{
            tradfriArrowSingle: #{ id: 0x07, parameters: [
                #{ name: "value", type: "uint16", max: 0xffff },
                #{ name: "value2", type: "uint16", max: 0xffff },
            ] },
            tradfriArrowHold: #{ id: 0x08, parameters: [#{ name: "value", type: "uint16", max: 0xffff }] },
            tradfriArrowRelease: #{ id: 0x09, parameters: [#{ name: "value", type: "uint16", max: 0xffff }] },
        },
    })
}

// ikeaBilresaDouble(): a double press of the BILRESA buttons arrives as an arrow command
fn bilresa_double() {
    extend(#{
        exposes: [e::action(["off_double", "on_double"])],
        from_zigbee: [#{ cluster: "genScenes", types: ["commandTradfriArrowSingle"],
            convert: |msg, meta| {
                if already_processed(msg, meta) { return (); }
                #{ action: `${if msg.data.value == 257 { "off" } else { "on" }}_double` }
            } }],
    })
}

// ikeaArrowClick({styrbar, bind: false})
fn arrow_click(styrbar) {
    extend(#{
        exposes: [e::action(["arrow_left_click", "arrow_left_hold", "arrow_left_release", "arrow_right_click", "arrow_right_hold", "arrow_right_release"])],
        from_zigbee: [
            #{ cluster: "genScenes", types: ["commandTradfriArrowSingle"],
               convert: |msg, meta| {
                   if already_processed(msg, meta) { return (); }
                   // sent on a toggle hold
                   if msg.data.value == 2 { return (); }
                   #{ action: `arrow_${if msg.data.value == 257 { "left" } else { "right" }}_click` }
               } },
            #{ cluster: "genScenes", types: ["commandTradfriArrowHold"],
               convert: |msg, meta| {
                   if already_processed(msg, meta) { return (); }
                   let direction = if msg.data.value == 3329 { "left" } else { "right" };
                   store_put(meta, "direction_" + msg.endpoint, direction);
                   #{ action: `arrow_${direction}_hold` }
               } },
            #{ cluster: "genScenes", types: ["commandTradfriArrowRelease"],
               convert: |msg, meta| {
                   if already_processed(msg, meta) { return (); }
                   if styrbar { store_put(meta, "arrow_release_" + msg.endpoint, date_now()); }
                   let key = "direction_" + msg.endpoint;
                   let direction = store_get(meta, key);
                   if direction == () { return (); }
                   store_clear(meta, key);
                   #{ action: `arrow_${direction}_release`, action_duration: msg.data.value / 1000.0 }
               } },
        ],
    })
}

// styrbarCommandOn(): the STYRBAR sends an "on" about 500 ms after an arrow is released, which is
// no press of the button (zigbee2mqtt issue 13335)
fn styrbar_command_on() {
    extend(#{
        exposes: [e::action(["on"])],
        from_zigbee: [#{ cluster: "genOnOff", types: ["commandOn"],
            convert: |msg, meta| {
                if already_processed(msg, meta) { return (); }
                if date_now() - store_get(meta, "arrow_release_" + msg.endpoint, 0) > 700 { #{ action: "on" } }
            } }],
    })
}

// tradfriCommandsOnOff()
fn tradfri_commands_on_off() {
    extend(#{
        exposes: [e::action(["toggle"])],
        from_zigbee: [#{ cluster: "genOnOff", types: ["commandToggle"],
            convert: |msg, meta| {
                if already_processed(msg, meta) { return (); }
                #{ action: postfix_with_endpoint_name("toggle", msg, meta) }
            } }],
    })
}

// tradfriCommandsLevelCtrl()
fn tradfri_commands_level_ctrl() {
    let actions = [
        ["commandStepWithOnOff", "brightness_up_click"],
        ["commandStep", "brightness_down_click"],
        ["commandMoveWithOnOff", "brightness_up_hold"],
        ["commandStopWithOnOff", "brightness_up_release"],
        ["commandMove", "brightness_down_hold"],
        ["commandStop", "brightness_down_release"],
        ["commandMoveToLevelWithOnOff", "toggle_hold"],
    ];
    extend(#{
        exposes: [e::action(actions.map(|a| a[1]))],
        from_zigbee: [#{ cluster: "genLevelCtrl", types: actions.map(|a| a[0]),
            convert: |msg, meta| {
                if already_processed(msg, meta) { return (); }
                for a in actions { if a[0] == msg.type { return #{ action: a[1] }; } }
            } }],
    })
}
