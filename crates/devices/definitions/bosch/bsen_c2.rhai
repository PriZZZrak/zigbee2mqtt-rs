// Bosch BSEN-C2 — Door/window contact II
// Port of the zigbee-herdsman-converters definition (src/devices/bosch.ts, "BSEN-C2").

import "general";
import "contact";

device(#{
    zigbee_model: ["RBSH-SWD-ZB"],
    model: "BSEN-C2",
    vendor: "Bosch",
    description: "Door/window contact II",
    ota: true,

    extend: [
        contact::door_window_contact_cluster(),
        bosch::handle_renamed_custom_cluster("boschSpecific", "boschDoorWindowContactCluster"),
        contact::report_contact_state(),
        contact::report_button_actions(false),
        contact::break_functionality(),
        general::battery_with_percentage_and_low_status(),
    ],
});
