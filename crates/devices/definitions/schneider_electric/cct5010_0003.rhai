// Schneider Electric CCT5010-0003 — Micro module dimmer with neutral lead
// Port of the zigbee-herdsman-converters definition (src/devices/schneider_electric.ts, "CCT5010-0003").

import "local";

device(#{
    zigbee_model: ["PUCK/UNIDIM/1"],
    model: "CCT5010-0003",
    vendor: "Schneider Electric",
    description: "Micro module dimmer with neutral lead",
    ota: true,

    exposes: [
        e::numeric("ballast_minimum_level", access::ALL).with_description("Specifies the minimum light output of the ballast").with_value_min(1).with_value_max(254),
        e::numeric("ballast_maximum_level", access::ALL).with_description("Specifies the maximum light output of the ballast").with_value_min(1).with_value_max(254),
        e::enum_("dimmer_mode", access::ALL, ["auto", "rc", "rl", "rl_led"]).with_description("Sets dimming mode to autodetect or fixed RC/RL/RL_LED mode (max load is reduced in RL_LED)"),
        e::enum_("action_l1", access::STATE, ["single", "hold"]).with_label("Last Action L1").with_description("Only relevant when Switch action L1 is set to scene. Triggered action on input L1 (single or hold)."),
        e::enum_("action_l2", access::STATE, ["single", "hold"]).with_label("Last Action L2").with_description("Only relevant when Switch action L2 is set to scene. Triggered action on input L2 (single or hold)."),
    ],

    from_zigbee: [
        local::fz_wiser_lighting_ballast_configuration(),
        // scene recall (single) / store (hold) of input L1 (endpoint 21) or L2 (endpoint 22)
        #{ cluster: "genScenes", types: ["commandRecall", "commandStore"],
           convert: |msg, meta| {
               let action = switch msg.type { "commandRecall" => "single", "commandStore" => "hold" };
               if action == () { return; }
               switch msg.endpoint { 21 => #{ action_l1: action }, 22 => #{ action_l2: action } }
           } },
    ],
    to_zigbee: [tz::ballast_config(), local::tz_wiser_dimmer_mode()],

    extend: [
        custom_cluster("lightingBallastCfg", 769, #{ "wiserControlMode": #{ id: 57344, type: 48, manufacturer_code: 4190, max: 255, write: true } }),
        custom_cluster("manuSpecificSchneiderLightSwitchConfiguration", 65303, #{ "ledIndication": #{ id: 0, type: 48, write: true, max: 255 }, "upSceneID": #{ id: 16, type: 32, write: true, max: 255 }, "upGroupID": #{ id: 17, type: 33, write: true, max: 65535 }, "downSceneID": #{ id: 32, type: 32, max: 255, write: true }, "downGroupID": #{ id: 33, type: 33, max: 65535, write: true }, "switchActions": #{ id: 1, type: 48, write: true, max: 255 } }, #{ manufacturer_code: 4190 }),
        light(#{ configure_reporting: true, level_config: #{}, power_on_behavior: false }),
        device_endpoints(#{ endpoints: [["l1", 21], ["l2", 22]] }),
        enum_lookup(#{ name: "switch_actions", lookup: [["light", 0], ["light_opposite", 254], ["dimmer", 1], ["dimmer_opposite", 253], ["standard_shutter", 2], ["standard_shutter_opposite", 252], ["schneider_shutter", 3], ["schneider_shutter_opposite", 251], ["scene", 4], ["toggle_light", 5], ["toggle_dimmer", 6], ["alternate_light", 7], ["alternate_dimmer", 8], ["not_used", 127]], cluster: "manuSpecificSchneiderLightSwitchConfiguration", attribute: "switchActions", description: "Set Switch Action for l1 Button.", endpoint_name: "l1" }),
        enum_lookup(#{ name: "switch_actions", lookup: [["light", 0], ["light_opposite", 254], ["dimmer", 1], ["dimmer_opposite", 253], ["standard_shutter", 2], ["standard_shutter_opposite", 252], ["schneider_shutter", 3], ["schneider_shutter_opposite", 251], ["scene", 4], ["toggle_light", 5], ["toggle_dimmer", 6], ["alternate_light", 7], ["alternate_dimmer", 8], ["not_used", 127]], cluster: "manuSpecificSchneiderLightSwitchConfiguration", attribute: "switchActions", description: "Set Switch Action for l2 Button.", endpoint_name: "l2" }),
    ],
});
