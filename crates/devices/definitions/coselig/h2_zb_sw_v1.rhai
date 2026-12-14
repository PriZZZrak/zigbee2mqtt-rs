// Coselig H2-ZB-SW-V1 — Four-channel switch
// Port of the zigbee-herdsman-converters definition (src/devices/coselig.ts, "H2-ZB-SW-V1").

device(#{
    zigbee_model: ["H2-ZB-SW-V1"],
    model: "H2-ZB-SW-V1",
    vendor: "Coselig",
    description: "Four-channel switch",
    ota: true,

    extend: [
        device_endpoints(#{ endpoints: [["ch1", 1], ["ch2", 2], ["ch3", 3], ["ch4", 4]] }),
        custom_cluster("h2ActionEvent", 64528, #{  }, #{ commands: #{ "actionEvent": #{ id: 0, parameters: [#{ "name": "action", "type": 32 }, #{ "name": "sequence", "type": 33 }] } } }),
        action_enum_lookup(#{ cluster: "h2ActionEvent", commands: ["commandActionEvent"], attribute: "action", endpoint_names: ["ch1", "ch2", "ch3", "ch4"], action_lookup: [["toggle", 1], ["brightness_move_up", 2], ["brightness_move_down", 3], ["brightness_stop", 4], ["color_temperature_cool", 5], ["color_temperature_warm", 6], ["color_temperature_move_cooler", 7], ["color_temperature_move_warmer", 8], ["color_temperature_stop", 9], ["on", 10], ["off", 11], ["scene", 12]] }),
        enum_lookup(#{ name: "mode", endpoint_name: "ch1", cluster: "genMultistateValue", attribute: "presentValue", lookup: [["button_multi", 0], ["button_toggle", 1], ["button_scene", 2], ["rocker_toggle", 3], ["rocker_follow", 4], ["rocker_reverse", 5]], description: "Input mode of the channel", reporting: #{ min: 0, max: "1_HOUR", change: 0 }, entity_category: "config" }),
        enum_lookup(#{ name: "mode", endpoint_name: "ch2", cluster: "genMultistateValue", attribute: "presentValue", lookup: [["button_multi", 0], ["button_toggle", 1], ["button_scene", 2], ["rocker_toggle", 3], ["rocker_follow", 4], ["rocker_reverse", 5]], description: "Input mode of the channel", reporting: #{ min: 0, max: "1_HOUR", change: 0 }, entity_category: "config" }),
        enum_lookup(#{ name: "mode", endpoint_name: "ch3", cluster: "genMultistateValue", attribute: "presentValue", lookup: [["button_multi", 0], ["button_toggle", 1], ["button_scene", 2], ["rocker_toggle", 3], ["rocker_follow", 4], ["rocker_reverse", 5]], description: "Input mode of the channel", reporting: #{ min: 0, max: "1_HOUR", change: 0 }, entity_category: "config" }),
        enum_lookup(#{ name: "mode", endpoint_name: "ch4", cluster: "genMultistateValue", attribute: "presentValue", lookup: [["button_multi", 0], ["button_toggle", 1], ["button_scene", 2], ["rocker_toggle", 3], ["rocker_follow", 4], ["rocker_reverse", 5]], description: "Input mode of the channel", reporting: #{ min: 0, max: "1_HOUR", change: 0 }, entity_category: "config" }),
    ],
});
