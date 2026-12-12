// Somgoms ZSTY-SM-1DMZG-US-W — Dimmer switch
// Port of the zigbee-herdsman-converters definition (src/devices/somgoms.ts, "ZSTY-SM-1DMZG-US-W").

device(#{
    zigbee_model: ["hpb9yts"],
    model: "ZSTY-SM-1DMZG-US-W",
    vendor: "Somgoms",
    description: "Dimmer switch",

    exposes: [
        e::light().with_brightness().set_access("state", access::STATE_SET).set_access("brightness", access::STATE_SET),
    ],

    from_zigbee: [tuya::fz_tuya_dimmer()],
    to_zigbee: [tuya::tz_tuya_dimmer_state(), tuya::tz_tuya_dimmer_level()],
});
