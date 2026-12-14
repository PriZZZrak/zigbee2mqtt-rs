// Third Reality, Inc 3RRE0194Z — Smart Outdoor Repeater
// Port of the zigbee-herdsman-converters definition (src/devices/third_reality.ts, "3RRE0194Z").

device(#{
    zigbee_model: ["3RRE0194Z"],
    model: "3RRE0194Z",
    vendor: "Third Reality, Inc",
    description: "Smart Outdoor Repeater",
    ota: true,

    extend: [
        on_off(),
        battery(),
    ],
});
