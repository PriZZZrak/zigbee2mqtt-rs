// Schneider Electric 545D6514 — LK FUGA wiser wireless double relay
// Port of the zigbee-herdsman-converters definition (src/devices/schneider_electric.ts, "545D6514").

device(#{
    zigbee_model: ["LK Switch"],
    model: "545D6514",
    vendor: "Schneider Electric",
    description: "LK FUGA wiser wireless double relay",
    endpoints: #{ l1: 1, l2: 2, s1: 21, s2: 22, s3: 23, s4: 24 },
    multi_endpoint: true,

    exposes: [
        e::switch_().with_endpoint("l1"),
        e::switch_().with_endpoint("l2"),
        e::action(["on_s*", "off_s*"]),
    ],

    from_zigbee: [fz::on_off(), fz::command_on(), fz::command_off()],
    to_zigbee: [tz::on_off()],

    extend: [
        custom_cluster("manuSpecificSchneiderLightSwitchConfiguration", 65303, #{ "ledIndication": #{ id: 0, type: 48, write: true, max: 255 }, "upSceneID": #{ id: 16, type: 32, write: true, max: 255 }, "upGroupID": #{ id: 17, type: 33, write: true, max: 65535 }, "downSceneID": #{ id: 32, type: 32, write: true, max: 255 }, "downGroupID": #{ id: 33, type: 33, write: true, max: 65535 }, "switchActions": #{ id: 1, type: 48, write: true, max: 255 } }, #{ manufacturer_code: 4190 }),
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
        // herdsman doesn't wait for these steps, here a failure fails the configure
        zcl::computed(|meta| {
            let steps = [];
            for ep in meta.device.endpoints {
                if 6 in ep.output_clusters || ep.id <= 2 {
                    steps.push(zcl::bind("genOnOff", #{ endpoint: ep.id }));
                    if ep.id <= 2 { steps.push(zcl::report("genOnOff", "onOff", 0, 3600, 0, #{ endpoint: ep.id })); }
                }
            }
            steps
        }),
    ],
});
