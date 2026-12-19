// Bosch BSEN-C2D — Door/window contact II [+M]
// Port of the zigbee-herdsman-converters definition (src/devices/bosch.ts, "BSEN-C2D").

import "general";
import "contact";

device(#{
    zigbee_model: ["RBSH-SWD2-ZB"],
    model: "BSEN-C2D",
    vendor: "Bosch",
    description: "Door/window contact II [+M]",

    extend: [
        contact::door_window_contact_cluster(),
        bosch::handle_renamed_custom_cluster("boschSpecific", "boschDoorWindowContactCluster"),
        contact::report_contact_state(),
        contact::report_button_actions(true),
        contact::break_functionality(),
        general::battery_with_percentage_and_low_status(),
    ],
});
