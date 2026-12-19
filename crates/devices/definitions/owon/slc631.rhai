// OWON SLC631 — Smart plug with doorbell press indicator
// Port of the zigbee-herdsman-converters definition (src/devices/owon.ts, "SLC631").

device(#{
    zigbee_model: ["SLC631"],
    model: "SLC631",
    vendor: "OWON",
    description: "Smart plug with doorbell press indicator",

    extend: [
        device_endpoints(#{ endpoints: [["l1", 1], ["l2", 2], ["l3", 3]] }),
        on_off(#{ endpoint_names: ["l1", "l2", "l3"], power_on_behavior: false }),
        ias_zone_alarm(#{ zone_type: "contact", zone_attributes: ["alarm_2"] }),
    ],

    configure: [
        // the coordinator as the CIE address (iasCieAddr) of the doorbell's zone
        zcl::for_endpoints([2], [
            zcl::bind("ssIasZone", #{ endpoint: 2 }),
            zcl::computed(|meta| zcl::write("ssIasZone", 16, "ieee_addr", meta.coordinator, #{ endpoint: 2 })),
        ]),
    ],
});
