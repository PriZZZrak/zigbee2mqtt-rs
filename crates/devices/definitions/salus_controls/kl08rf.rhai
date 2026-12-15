// Salus Controls KL08RF — iT600 8-zone wiring centre
// Port of the zigbee-herdsman-converters definition (src/devices/salus_controls.ts, "KL08RF").
// The thermostats pair with its zones through its network address, kept at start (herdsman keeps
// the device itself, whose address follows a rejoin: an announce updates the kept address).

import "it600";

device(#{
    // Reports no modelId
    fingerprint: [
        #{ manufacturer_name: "Computime", type: "Router", endpoints: [#{ id: 8, profile_id: 260 }] },
    ],
    model: "KL08RF",
    vendor: "Salus Controls",
    description: "iT600 8-zone wiring centre",
    ota: true,

    extend: [
        it600::gateway_basic(),
        it600::cluster(),
        it600::time_sync(1, 8),
        force_power_source("Mains (single phase)"),
    ],

    // Needed for the zone pairing of the thermostats
    on_event: [#{ events: ["start", "deviceAnnounce"], actions: |event, meta| {
        if event == "start" || store_get("salusIt600", "wiringCentre") != () {
            store_put("salusIt600", "wiringCentre", meta.device.network_address);
        }
    } }],
});
