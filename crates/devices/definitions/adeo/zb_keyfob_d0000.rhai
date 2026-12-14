// ADEO ZB-Keyfob-D0000 — Security system key fob
// Port of the zigbee-herdsman-converters definition (src/devices/adeo.ts, "ZB-Keyfob-D0000").

device(#{
    zigbee_model: ["ZB-Keyfob-D0000"],
    model: "ZB-Keyfob-D0000",
    vendor: "ADEO",
    description: "Security system key fob",

    exposes: [
        e::action(["panic", "disarm", "arm_day_zones", "arm_all_zones"]),
    ],

    from_zigbee: [fz::command_arm(), fz::command_panic()],

    extend: [
        ias_arm_command_default_response(),
    ],
});
