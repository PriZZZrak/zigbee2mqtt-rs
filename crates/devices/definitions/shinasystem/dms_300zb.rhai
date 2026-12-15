// ShinaSystem DMS-300ZB — SiHAS dual motion sensor
// Port of the zigbee-herdsman-converters definition (src/devices/shinasystem.ts, "DMS-300ZB").
//
// `DMS300_IN` (msOccupancySensing) and `DMS300_OUT` (IAS zone status) keep the last value of
// each sensor per endpoint, to publish `occupancy_or` / `occupancy_and` of both.

fn occupancy(msg, meta, own, other, value) {
    store_put(meta, own + "_" + msg.endpoint, value);
    let other = store_get(meta, other + "_" + msg.endpoint, 0);
    let payload = #{};
    payload[own] = (value & 1) > 0;
    payload.occupancy_or = ((value | other) & 1) > 0;
    payload.occupancy_and = ((value & other) & 1) > 0;
    payload
}

device(#{
    zigbee_model: ["DMS-300Z"],
    model: "DMS-300ZB",
    vendor: "ShinaSystem",
    description: "SiHAS dual motion sensor",
    ota: true,

    exposes: [
        e::battery(),
        e::battery_voltage(),
        e::binary("occupancy_in", access::STATE, true, false).with_description("Indicates whether \"IN\" Sensor of the device detected occupancy"),
        e::binary("occupancy_out", access::STATE, true, false).with_description("Indicates whether \"OUT\" Sensor of the device detected occupancy"),
        e::binary("occupancy_or", access::STATE, true, false).with_description("Indicates whether \"IN or OUT\" Sensor of the device detected occupancy"),
        e::binary("occupancy_and", access::STATE, true, false).with_description("Indicates whether \"IN and OUT\" Sensor of the device detected occupancy"),
        e::numeric("occupancy_timeout", access::ALL).with_unit("s").with_value_min(0).with_value_max(3600),
    ],

    from_zigbee: [
        fz::battery(#{ voltage_to_percentage: "3V_2100" }),
        #{
            cluster: "ssIasZone",
            types: ["commandStatusChangeNotification"],
            convert: |msg, meta| occupancy(msg, meta, "occupancy_out", "occupancy_in", msg.data.zonestatus),
        },
        #{
            cluster: "msOccupancySensing",
            types: ["attributeReport", "readResponse"],
            options: [e::no_occupancy_since_false()],
            convert: |msg, meta| occupancy(msg, meta, "occupancy_in", "occupancy_out", msg.data.occupancy),
        },
        fz::occupancy_timeout(),
    ],

    // tz.occupancy_timeout
    to_zigbee: [#{
        key: ["occupancy_timeout"],
        convert_set: |key, value, meta| {
            assert_number(value);
            #{
                actions: [zcl::write("msOccupancySensing", "pirOToUDelay", "uint16", value)],
                state: #{ occupancy_timeout: value },
            }
        },
        convert_get: |key, meta| [zcl::read("msOccupancySensing", ["pirOToUDelay"])],
    }],

    configure: [
        zcl::bind("genPowerCfg", #{ endpoint: 1 }),
        zcl::bind("msOccupancySensing", #{ endpoint: 1 }),
        zcl::bind("ssIasZone", #{ endpoint: 1 }),
        zcl::report("genPowerCfg", "batteryVoltage", 30, 21600, 1, #{ endpoint: 1 }),
        zcl::read("genPowerCfg", ["batteryVoltage"], #{ endpoint: 1 }),
        zcl::report("msOccupancySensing", "occupancy", 1, 600, 1, #{ endpoint: 1 }),
        zcl::report("ssIasZone", "zoneStatus", 1, 600, 1, #{ endpoint: 1 }),
        zcl::read("msOccupancySensing", ["pirOToUDelay"], #{ endpoint: 1 }),
    ],
});
