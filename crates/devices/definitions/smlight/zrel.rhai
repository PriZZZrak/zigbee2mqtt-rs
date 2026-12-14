// SMLIGHT ZREL — Zigbee-Ethernet router
// Port of the zigbee-herdsman-converters definition (src/devices/smlight.ts, "ZREL").

device(#{
    zigbee_model: ["ZREL"],
    model: "ZREL",
    vendor: "SMLIGHT",
    description: "Zigbee-Ethernet router",
    ota: true,

    extend: [
        identify(),
        link_quality(#{ reporting: true }),
    ],
});
