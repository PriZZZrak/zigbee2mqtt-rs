// Namron 4512735 — Multiprise with 4 AC outlets and 2 USB super charging ports (16A)
// Port of the zigbee-herdsman-converters definition (src/devices/namron.ts, "4512735").

device(#{
    zigbee_model: ["4512735"],
    model: "4512735",
    vendor: "Namron",
    description: "Multiprise with 4 AC outlets and 2 USB super charging ports (16A)",
    ota: true,

    extend: [
        device_endpoints(#{ endpoints: [["l1", 1], ["l2", 2], ["l3", 3], ["l4", 4], ["l5", 5]] }),
        on_off(#{ endpoint_names: ["l1", "l2", "l3", "l4", "l5"], power_on_behavior: false }),
        force_power_source("Mains (single phase)"),
    ],
});
