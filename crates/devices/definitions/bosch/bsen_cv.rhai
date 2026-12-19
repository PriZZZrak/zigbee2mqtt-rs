// Bosch BSEN-CV — Door/window contact II plus
// Port of the zigbee-herdsman-converters definition (src/devices/bosch.ts, "BSEN-CV").

import "general";
import "contact";

device(#{
    zigbee_model: ["RBSH-SWDV-ZB"],
    model: "BSEN-CV",
    vendor: "Bosch",
    description: "Door/window contact II plus",

    extend: [
        contact::door_window_contact_cluster(),
        bosch::handle_renamed_custom_cluster("boschSpecific", "boschDoorWindowContactCluster"),
        contact::report_contact_state(),
        contact::report_button_actions(false),
        contact::vibration_detection(),
        contact::break_functionality(),
        general::battery_with_percentage_and_low_status(),
    ],
});
