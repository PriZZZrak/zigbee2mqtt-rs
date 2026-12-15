// Heiman HS2IRC — Smart IR Control
// Port of the zigbee-herdsman-converters definition (src/devices/heiman.ts, "HS2IRC").

import "ir_remote";

device(#{
    fingerprint: [#{ model_id: "IRControl2-EF-3.0", manufacturer_name: "HEIMAN" }],
    model: "HS2IRC",
    vendor: "Heiman",
    description: "Smart IR Control",

    extend: [ir_remote::custom_cluster()],

    from_zigbee: [ir_remote::fz()],
    to_zigbee: [ir_remote::tz()],

    configure: [zcl::bind("heimanSpecificInfraRedRemote", #{ endpoint: 1 })],
});
