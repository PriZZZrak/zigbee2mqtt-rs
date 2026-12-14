// Develco ZHOT201 — Motion, temperature and illuminance sensor
// Port of the zigbee-herdsman-converters definition (src/devices/develco.ts, "ZHOT201").

device(#{
    zigbee_model: ["ZHOT201", "ZHOT101 - ZigBee Occupancy, Temperature & Light Sensor"],
    model: "ZHOT201",
    vendor: "Develco",
    description: "Motion, temperature and illuminance sensor",
    from_zigbee: [
        // The device sends a truncated (3 byte) zone status change notification that
        // zigbee-herdsman can't parse
        #{
            cluster: "ssIasZone",
            types: ["raw"],
            convert: |msg, meta| {
                let data = msg.data.raw;
                if data.len() != 6 || data[2] != 0 { return (); }
                let zone_status = data[3] + data[4] * 256;
                #{ tamper: (zone_status & 4) > 0, battery_low: (zone_status & 8) > 0 }
            },
        },
    ],

    extend: [
        occupancy(#{ pir_config: ["otu_delay", "uto_delay", "uto_threshold"] }),
        temperature(),
        illuminance(),
        ias_zone_alarm(#{ zone_type: "generic", zone_attributes: ["tamper", "battery_low"] }),
    ],
});
