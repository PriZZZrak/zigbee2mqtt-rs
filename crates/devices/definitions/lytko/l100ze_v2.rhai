// Lytko L100Ze.v2 — Floor heating thermostat Lytko 100 (round), Zigbee
// Not in zigbee-herdsman-converters 26.139.0. From Lytko's external converter L101Ze_z2m.js
// (https://t.me/LytkoG).

import "l101ze_v2";

device(#{
    zigbee_model: ["L100Ze.v2"],
    model: "L100Ze.v2",
    vendor: "Lytko",
    description: "Floor heating thermostat Lytko 100 (round), Zigbee",

    from_zigbee: l101ze_v2::fz_single(),
    to_zigbee: l101ze_v2::tz_single(),
    exposes: l101ze_v2::single_exposes(),
    configure: l101ze_v2::single_configure(),
});
