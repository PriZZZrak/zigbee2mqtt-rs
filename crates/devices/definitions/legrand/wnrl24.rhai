// Legrand WNRL24 — Wired remote smart switch with Netatmo
// Port of the zigbee-herdsman-converters definition (src/devices/legrand.ts, "WNRL24").

device(#{
    zigbee_model: [" Wired remote on / off switch", "Wired remote on / off switch"],
    model: "WNRL24",
    vendor: "Legrand",
    description: "Wired remote smart switch with Netatmo",
    publish_duplicate_transaction: true,
    ota: true,

    exposes: [
        e::action(["identify", "on", "off", "toggle", "brightness_move_up", "brightness_move_down", "brightness_stop"]),
    ],

    from_zigbee: [fz::identify(), fz::command_on(), fz::command_off(), fz::command_toggle(), fz::command_move(), fz::command_stop()],

    configure: [
        zcl::bind("genIdentify", #{ endpoint: 1 }),
        zcl::bind("genOnOff", #{ endpoint: 1 }),
        zcl::bind("genLevelCtrl", #{ endpoint: 1 }),
    ],
});
