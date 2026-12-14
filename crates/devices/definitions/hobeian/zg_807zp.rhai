// HOBEIAN ZG-807ZP — USB router(AC85~250V)
// Port of the zigbee-herdsman-converters definition (src/devices/hobeian.ts, "ZG-807ZP").

device(#{
    zigbee_model: ["ZG-807ZP"],
    model: "ZG-807ZP",
    vendor: "HOBEIAN",
    description: "USB router(AC85~250V)",

    from_zigbee: [fz::linkquality_from_basic()],
});
