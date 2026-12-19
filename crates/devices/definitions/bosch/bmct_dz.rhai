// Bosch BMCT-DZ — Phase-cut dimmer
// Port of the zigbee-herdsman-converters definition (src/devices/bosch.ts, "BMCT-DZ").

import "bmct";

// boschBmctExtend.brightnessRange(): a new limit is checked against the other one, read first
fn brightness_range() {
    extend(#{
        exposes: |device, options| {
            if is_dummy_device(device) { return []; }
            [
                e::numeric("minimum_brightness", access::ALL)
                    .with_label("Raise minimum brightness")
                    .with_description("This raises the minimum brightness level of the connected light")
                    .with_value_min(0).with_value_max(255).with_category("config"),
                e::numeric("maximum_brightness", access::ALL)
                    .with_label("Lower maximum brightness")
                    .with_description("This lowers the maximum brightness level of the connected light")
                    .with_value_min(0).with_value_max(255).with_category("config"),
            ]
        },
        from_zigbee: [#{
            cluster: "boschEnergyDevice", types: ["attributeReport", "readResponse"],
            convert: |msg, meta| {
                let result = #{};
                if msg.data.minimumBrightness != () { result.minimum_brightness = msg.data.minimumBrightness; }
                if msg.data.maximumBrightness != () { result.maximum_brightness = msg.data.maximumBrightness; }
                result
            },
        }],
        to_zigbee: [#{
            key: ["minimum_brightness", "maximum_brightness"],
            convert_set: |key, value, meta| {
                let limit = to_number(value);
                if key == "minimum_brightness" {
                    zcl::read_then(zcl::read("boschEnergyDevice", ["maximumBrightness"]), |values, meta| {
                        if limit >= values.maximumBrightness { throw "The minimum brightness must be lower than the maximum brightness!"; }
                        #{ actions: [zcl::write("boschEnergyDevice", [["minimumBrightness", limit]])], state: #{ minimum_brightness: value } }
                    })
                } else {
                    zcl::read_then(zcl::read("boschEnergyDevice", ["minimumBrightness"]), |values, meta| {
                        if limit <= values.minimumBrightness { throw "The maximum brightness must be higher than the minimum brightness!"; }
                        #{ actions: [zcl::write("boschEnergyDevice", [["maximumBrightness", limit]])], state: #{ maximum_brightness: value } }
                    })
                }
            },
            convert_get: |key, meta| zcl::read("boschEnergyDevice", [if key == "minimum_brightness" { "minimumBrightness" } else { "maximumBrightness" }]),
        }],
        configure: [zcl::read("boschEnergyDevice", ["minimumBrightness", "maximumBrightness"], #{ endpoint: 1 })],
    })
}

device(#{
    zigbee_model: ["RBSH-MMD-ZB-EU"],
    model: "BMCT-DZ",
    vendor: "Bosch",
    description: "Phase-cut dimmer",
    ota: true,

    extend: [
        bosch::handle_zcl_version_read_request(),
        custom_cluster("boschEnergyDevice", 64672, #{ "switchType": #{ id: 1, type: 48, write: true, max: 255 }, "childLock": #{ id: 8, type: 16, write: true }, "dimmerType": #{ id: 34, type: 48, write: true, max: 255 }, "minimumBrightness": #{ id: 37, type: 32, write: true, max: 255 }, "maximumBrightness": #{ id: 38, type: 32, write: true, max: 255 }, "switchMode": #{ id: 49, type: 16, write: true } }, #{ manufacturer_code: 4617 }),
        bosch::handle_renamed_custom_cluster("boschSpecific", "boschEnergyDevice"),
        light(#{ configure_reporting: true, level_config: #{ features: ["on_level", "current_level_startup"] }, power_on_behavior: true, effect: false }),
        bmct::switch_type([["button", 5], ["none", 0]]),
        bmct::report_switch_action([["button", 5], ["none", 0]]),
        bmct::switch_mode([["coupled", 0], ["decoupled", 1]], [["button", 5], ["none", 0]]),
        bmct::child_lock(),
        brightness_range(),
        enum_lookup(#{ name: "dimmer_type", cluster: "boschEnergyDevice", attribute: "dimmerType", description: "Select the appropriate dimmer type for your lamps. Make sure that you are only using dimmable lamps.", lookup: [["leading_edge_phase_cut", 0], ["trailing_edge_phase_cut", 1]], entity_category: "config" }),
    ],
});
