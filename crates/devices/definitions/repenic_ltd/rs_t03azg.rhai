// Repenic Ltd. RS-T03AZG — Smart plug with power monitoring
// Port of the zigbee-herdsman-converters definition (src/devices/repenic_ltd.ts, "RS-T03AZG").

device(#{
    zigbee_model: ["RS-T03AZG", "RS-R03AZG"],
    model: "RS-T03AZG",
    vendor: "Repenic Ltd.",
    description: "Smart plug with power monitoring",

    extend: [
        on_off(#{ power_on_behavior: false }),
        electricity_meter(),
        custom_cluster("repenicPrivateE00B", 57355, #{ "remoteMode": #{ id: 0, type: 48, write: true, max: 255 } }),
        enum_lookup(#{ name: "remote_mode", cluster: "repenicPrivateE00B", attribute: "remoteMode", description: "Remote controller mode: with load or remote only", lookup: [["load", 0], ["remote", 1]] }),
    ],
});
