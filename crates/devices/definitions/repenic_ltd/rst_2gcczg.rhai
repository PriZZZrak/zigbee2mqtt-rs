// Repenic Ltd. RST-2GCCZG — 2 channel smart plug with power monitoring
// Port of the zigbee-herdsman-converters definition (src/devices/repenic_ltd.ts, "RST-2GCCZG").

device(#{
    zigbee_model: ["RST-2GCCZG"],
    model: "RST-2GCCZG",
    vendor: "Repenic Ltd.",
    description: "2 channel smart plug with power monitoring",

    extend: [
        device_endpoints(#{ endpoints: [["l1", 1], ["l2", 2]] }),
        on_off(#{ power_on_behavior: true, endpoint_names: ["l1", "l2"] }),
        electricity_meter(#{ endpoint_names: ["l1", "l2"] }),
    ],
});
