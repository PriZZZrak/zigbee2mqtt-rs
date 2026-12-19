// IKEA E1524/E1810 — TRADFRI remote control
// Port of the zigbee-herdsman-converters definition (src/devices/ikea.ts, "E1524/E1810").

import "local";

device(#{
    zigbee_model: ["TRADFRI remote control"],
    model: "E1524/E1810",
    vendor: "IKEA",
    description: "TRADFRI remote control",
    ota: true,

    extend: [
        custom_cluster("manuSpecificIkeaUnknown", 64636, #{  }, #{ manufacturer_code: 4476 }),
        local::gen_scenes_cluster(),
        ikea::configure_remote(),
        identify(#{ is_sleepy: true }),
        local::tradfri_commands_on_off(),
        local::tradfri_commands_level_ctrl(),
        local::arrow_click(false),
        ikea::battery(),
        ikea::handle_app_version_read_request(),
    ],
});
