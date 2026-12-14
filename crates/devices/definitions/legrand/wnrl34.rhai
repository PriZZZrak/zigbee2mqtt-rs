// Legrand WNRL34 — Wired home & away switch
// Port of the zigbee-herdsman-converters definition (src/devices/legrand.ts, "WNRL34").

device(#{
    zigbee_model: [" Wired master SW Home / Away", "Wired master SW Home / Away"],
    model: "WNRL34",
    vendor: "Legrand",
    description: "Wired home & away switch",
    ota: true,

    exposes: [
        e::action(["enter", "leave", "sleep", "wakeup"]),
    ],

    from_zigbee: [legrand::fz_scenes()],

    extend: [
        legrand::devices_cluster(),
    ],

    configure: [
        zcl::bind("genIdentify", #{ endpoint: 1 }),
    ],
});
