// TERNCY TERNCY-PP01 — Awareness switch
// Port of the zigbee-herdsman-converters definition (src/devices/terncy.ts, "TERNCY-PP01").

import "local";

device(#{
    zigbee_model: ["TERNCY-PP01"],
    model: "TERNCY-PP01",
    vendor: "TERNCY",
    description: "Awareness switch",
    from_zigbee: [fz::occupancy_with_timeout(), local::terncy_raw(), local::terncy_pp01_motion()],
    to_zigbee: [],
    exposes: [
        e::occupancy(),
        e::binary("occupancy_left", access::STATE, true, false).with_description("Motion detected by the left sensor"),
        e::binary("occupancy_right", access::STATE, true, false).with_description("Motion detected by the right sensor"),
        e::enum_("action_side", access::STATE, ["left", "right"]).with_description("Side of the most recent motion detection"),
        e::action(["single", "double", "triple", "quadruple"]),
    ],
    extend: [
        local::aduro_smart_cluster(),
        battery(#{ dont_divide_percentage: true }),
        numeric(#{ name: "temperature", cluster: "msTemperatureMeasurement", attribute: "measuredValue", reporting: #{ min: "10_SECONDS", max: "1_HOUR", change: 100 }, description: "Measured temperature value", unit: "°C", scale: 10, access: "STATE_GET" }),
        illuminance(#{ scale: "raw" }),
    ],
});
