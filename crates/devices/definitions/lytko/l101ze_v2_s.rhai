// Lytko L101Ze.v2-S — Relay with wired switch Lytko 101 NS, Zigbee
// Not in zigbee-herdsman-converters 26.139.0. From Lytko's external converter L101Ze_z2m.js
// (https://t.me/LytkoG).

import "l101ze_v2";

device(#{
    zigbee_model: ["L101Ze.v2-S"],
    model: "L101Ze.v2-S",
    vendor: "Lytko",
    description: "Relay with wired switch Lytko 101 NS, Zigbee",
    endpoints: [["button", 3], ["l1", 1]],
    multi_endpoint: true,

    from_zigbee: l101ze_v2::fz_multi(),
    to_zigbee: l101ze_v2::tz_multi(),
    exposes: [l101ze_v2::contact_expose("button")]
        + l101ze_v2::switch_exposes("l1")
        + [l101ze_v2::contact_expose("l1")]
        + l101ze_v2::meter_exposes("l1")
        + l101ze_v2::fault_exposes("l1")
        + [
            e::action([
                "single_button", "double_button", "hold_button", "press_button", "release_button",
                "single_l1", "double_l1", "hold_l1", "press_l1", "release_l1",
            ]),
            l101ze_v2::recovery_expose(),
        ],
    configure: l101ze_v2::single_switch_configure(),
});
