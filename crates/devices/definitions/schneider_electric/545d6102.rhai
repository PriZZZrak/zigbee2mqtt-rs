// Schneider Electric 545D6102 — LK FUGA wiser wireless dimmer
// Port of the zigbee-herdsman-converters definition (src/devices/schneider_electric.ts, "545D6102").

device(#{
    zigbee_model: ["LK Dimmer"],
    model: "545D6102",
    vendor: "Schneider Electric",
    description: "LK FUGA wiser wireless dimmer",
    endpoints: #{ l1: 3, s1: 21, s2: 22, s3: 23, s4: 24 },
    multi_endpoint: true,

    exposes: [
        e::numeric("ballast_minimum_level", access::ALL).with_description("Specifies the minimum light output of the ballast").with_value_min(1).with_value_max(254).with_endpoint("l1"),
        e::numeric("ballast_maximum_level", access::ALL).with_description("Specifies the maximum light output of the ballast").with_value_min(1).with_value_max(254).with_endpoint("l1"),
        e::enum_("dimmer_mode", access::ALL, ["RC", "RL"]).with_description("Controls Capacitive or Inductive Dimming Mode").with_endpoint("l1"),
        e::action(["on", "off", "brightness_move_up", "brightness_move_down", "brightness_stop", "recall_*"]),
    ],

    from_zigbee: [
        // fzLocal.schneider_lighting_ballast_configuration
        #{ cluster: "lightingBallastCfg", types: ["attributeReport", "readResponse"],
           convert: |msg, meta| {
               let result = fz::lighting_ballast_configuration().convert(msg, meta);
               if result != () && "wiserControlMode" in msg.data {
                   result.dimmer_mode = switch msg.data.wiserControlMode { 1 => "RC", 2 => "RL" };
               }
               result
           } },
        fz::command_recall(),
        fz::command_on(),
        fz::command_off(),
        fz::command_move(),
        fz::command_stop(),
    ],
    to_zigbee: [
        tz::ballast_config(),
        // tzLocal.schneider_dimmer_mode
        #{ key: ["dimmer_mode"],
           convert_set: |key, value, meta| {
               let mode = get_from_lookup(value, [["RC", 1], ["RL", 2]]);
               #{ actions: [zcl::write("lightingBallastCfg", "wiserControlMode", "enum8", mode, #{ manufacturer_code: 4190 })],
                  state: #{ dimmer_mode: value } }
           },
           convert_get: |key, meta| [zcl::read("lightingBallastCfg", ["wiserControlMode"], #{ manufacturer_code: 4190 })] },
    ],

    extend: [
        // Record the factory default bindings for easy removal/change after deviceInterview
        extend(#{ on_event: [#{ events: ["deviceInterview"],
            actions: |event, meta| {
                let steps = [];
                for ep in meta.device.endpoints {
                    let clusters = switch ep.id { 21 | 22 => ["genOnOff", "genLevelCtrl"], 23 | 24 => ["genScenes"], _ => [] };
                    for cluster in clusters {
                        steps.push(zcl::record_binding(cluster, #{ endpoint: ep.id, target: meta.device.ieee_address, target_endpoint: 3 }));
                    }
                }
                steps
            } }] }),
        light(#{ endpoint_names: ["l1"], configure_reporting: true, level_config: #{} }),
        custom_cluster("manuSpecificSchneiderLightSwitchConfiguration", 65303, #{ "ledIndication": #{ id: 0, type: 48, write: true, max: 255 }, "upSceneID": #{ id: 16, type: 32, write: true, max: 255 }, "upGroupID": #{ id: 17, type: 33, write: true, max: 65535 }, "downSceneID": #{ id: 32, type: 32, write: true, max: 255 }, "downGroupID": #{ id: 33, type: 33, write: true, max: 65535 }, "switchActions": #{ id: 1, type: 48, write: true, max: 255 } }, #{ manufacturer_code: 4190 }),
        custom_cluster("lightingBallastCfg", 769, #{ "wiserControlMode": #{ id: 57344, type: 48, manufacturer_code: 4190, write: true, max: 255 } }),
        enum_lookup(#{ name: "indicator_mode", lookup: [["reverse_with_load", 2], ["consistent_with_load", 0], ["always_off", 3], ["always_on", 1], ["flash_on_click", 4]], cluster: "manuSpecificSchneiderLightSwitchConfiguration", attribute: "ledIndication", description: "Set Indicator Mode for s1 switch.", endpoint_name: "s1" }),
        enum_lookup(#{ name: "indicator_mode", lookup: [["reverse_with_load", 2], ["consistent_with_load", 0], ["always_off", 3], ["always_on", 1], ["flash_on_click", 4]], cluster: "manuSpecificSchneiderLightSwitchConfiguration", attribute: "ledIndication", description: "Set Indicator Mode for s2 switch.", endpoint_name: "s2" }),
        enum_lookup(#{ name: "indicator_mode", lookup: [["reverse_with_load", 2], ["consistent_with_load", 0], ["always_off", 3], ["always_on", 1], ["flash_on_click", 4]], cluster: "manuSpecificSchneiderLightSwitchConfiguration", attribute: "ledIndication", description: "Set Indicator Mode for s3 switch.", endpoint_name: "s3" }),
        enum_lookup(#{ name: "indicator_mode", lookup: [["reverse_with_load", 2], ["consistent_with_load", 0], ["always_off", 3], ["always_on", 1], ["flash_on_click", 4]], cluster: "manuSpecificSchneiderLightSwitchConfiguration", attribute: "ledIndication", description: "Set Indicator Mode for s4 switch.", endpoint_name: "s4" }),
        enum_lookup(#{ name: "switch_actions", lookup: [["light", 0], ["light_opposite", 254], ["dimmer", 1], ["dimmer_opposite", 253], ["standard_shutter", 2], ["standard_shutter_opposite", 252], ["schneider_shutter", 3], ["schneider_shutter_opposite", 251], ["scene", 4], ["toggle_light", 5], ["toggle_dimmer", 6], ["alternate_light", 7], ["alternate_dimmer", 8], ["not_used", 127]], cluster: "manuSpecificSchneiderLightSwitchConfiguration", attribute: "switchActions", description: "Set Switch Action for s1 Button.", endpoint_name: "s1" }),
        enum_lookup(#{ name: "switch_actions", lookup: [["light", 0], ["light_opposite", 254], ["dimmer", 1], ["dimmer_opposite", 253], ["standard_shutter", 2], ["standard_shutter_opposite", 252], ["schneider_shutter", 3], ["schneider_shutter_opposite", 251], ["scene", 4], ["toggle_light", 5], ["toggle_dimmer", 6], ["alternate_light", 7], ["alternate_dimmer", 8], ["not_used", 127]], cluster: "manuSpecificSchneiderLightSwitchConfiguration", attribute: "switchActions", description: "Set Switch Action for s2 Button.", endpoint_name: "s2" }),
        enum_lookup(#{ name: "switch_actions", lookup: [["light", 0], ["light_opposite", 254], ["dimmer", 1], ["dimmer_opposite", 253], ["standard_shutter", 2], ["standard_shutter_opposite", 252], ["schneider_shutter", 3], ["schneider_shutter_opposite", 251], ["scene", 4], ["toggle_light", 5], ["toggle_dimmer", 6], ["alternate_light", 7], ["alternate_dimmer", 8], ["not_used", 127]], cluster: "manuSpecificSchneiderLightSwitchConfiguration", attribute: "switchActions", description: "Set Switch Action for s3 Button.", endpoint_name: "s3" }),
        enum_lookup(#{ name: "switch_actions", lookup: [["light", 0], ["light_opposite", 254], ["dimmer", 1], ["dimmer_opposite", 253], ["standard_shutter", 2], ["standard_shutter_opposite", 252], ["schneider_shutter", 3], ["schneider_shutter_opposite", 251], ["scene", 4], ["toggle_light", 5], ["toggle_dimmer", 6], ["alternate_light", 7], ["alternate_dimmer", 8], ["not_used", 127]], cluster: "manuSpecificSchneiderLightSwitchConfiguration", attribute: "switchActions", description: "Set Switch Action for s4 Button.", endpoint_name: "s4" }),
    ],

    configure: [
        zcl::bind("lightingBallastCfg", #{ endpoint: 3 }),
        // herdsman doesn't wait for the binds of the front switches, here a failure fails the configure
        zcl::for_endpoints([21, 22], [zcl::bind("genOnOff"), zcl::bind("genLevelCtrl")]),
        zcl::for_endpoints([23, 24], [zcl::bind("genScenes")]),
    ],
});
