// IKEA E2001/E2002/E2313 — STYRBAR remote control
// Port of the zigbee-herdsman-converters definition (src/devices/ikea.ts, "E2001/E2002/E2313").

import "local";

device(#{
    zigbee_model: ["Remote Control N2"],
    model: "E2001/E2002/E2313",
    vendor: "IKEA",
    description: "STYRBAR remote control",
    ota: true,

    extend: [
        custom_cluster("manuSpecificIkeaUnknown", 64636, #{  }, #{ manufacturer_code: 4476 }),
        local::gen_scenes_cluster(),
        ikea::configure_styrbar(),
        identify(#{ is_sleepy: true }),
        local::styrbar_command_on(),
        commands_on_off(#{ commands: ["off"], bind: false }),
        commands_level_ctrl(#{ commands: ["brightness_move_up", "brightness_move_down", "brightness_stop"], bind: false }),
        local::arrow_click(true),
        ikea::battery(),
    ],
});
