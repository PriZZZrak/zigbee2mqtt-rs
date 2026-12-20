// Lytko L101Ze.v2-SS — Two relays with wired switches Lytko 101 NS, Zigbee
// Not in zigbee-herdsman-converters 26.139.0. From Lytko's external converter L101Ze_z2m.js
// (https://t.me/LytkoG).

import "l101ze_v2";

device(#{
    zigbee_model: ["L101Ze.v2-SS"],
    model: "L101Ze.v2-SS",
    vendor: "Lytko",
    description: "Two relays with wired switches Lytko 101 NS, Zigbee",
    endpoints: [["l1", 1], ["l2", 2]],
    multi_endpoint: true,

    from_zigbee: l101ze_v2::fz_multi(),
    to_zigbee: l101ze_v2::tz_multi(),
    exposes: l101ze_v2::switch_exposes("l1")
        + [l101ze_v2::contact_expose("l1")]
        + l101ze_v2::meter_exposes("l1")
        + l101ze_v2::fault_exposes("l1")
        + l101ze_v2::switch_exposes("l2")
        + [l101ze_v2::contact_expose("l2")]
        + l101ze_v2::meter_exposes("l2")
        + l101ze_v2::fault_exposes("l2")
        + [
            e::action([
                "single_l1", "double_l1", "hold_l1", "press_l1", "release_l1",
                "single_l2", "double_l2", "hold_l2", "press_l2", "release_l2",
            ]),
            l101ze_v2::recovery_expose(),
        ],
    configure: l101ze_v2::configure_ss(),
});
