// SONOFF CAM-Router — CAM Outdoor DUO Dual-Lens Smart Security Camera with Switchable Zigbee Hub and Router Modes
// Port of the zigbee-herdsman-converters definition (src/devices/sonoff.ts, "CAM-Router").

device(#{
    zigbee_model: ["CAM-Router"],
    model: "CAM-Router",
    vendor: "SONOFF",
    description: "CAM Outdoor DUO Dual-Lens Smart Security Camera with Switchable Zigbee Hub and Router Modes",

    from_zigbee: [fz::linkquality_from_basic()],

    extend: [
        force_power_source("Mains (single phase)"),
    ],
});
