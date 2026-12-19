// OWON PIR313-E — Motion sensor
// Port of the zigbee-herdsman-converters definition (src/devices/owon.ts, "PIR313-E").

fn measurements(endpoint) {
    [
        zcl::bind("msTemperatureMeasurement", #{ endpoint: endpoint }),
        zcl::bind("msRelativeHumidity", #{ endpoint: endpoint }),
        zcl::report("msTemperatureMeasurement", "measuredValue", 60, 3600, 50, #{ endpoint: endpoint }),
        zcl::report("msRelativeHumidity", "measuredValue", 60, 3600, 100, #{ endpoint: endpoint }),
    ]
}

device(#{
    zigbee_model: ["PIR313-E", "PIR313"],
    model: "PIR313-E",
    vendor: "OWON",
    description: "Motion sensor",

    exposes: [
        e::occupancy(),
        e::tamper(),
        e::battery_low(),
        e::battery(),
        e::temperature(),
        e::humidity(),
    ],

    from_zigbee: [fz::battery(), fz::ias_occupancy_alarm_1(), fz::temperature(), fz::humidity(), fz::occupancy_timeout()],

    extend: [
        illuminance(#{ reporting: #{ min: 300, max: 3600, change: 100 } }),
    ],

    configure: [
        zcl::bind("genPowerCfg", #{ endpoint: 1 }),
        zcl::report("genPowerCfg", "batteryPercentageRemaining", 3600, 65000, 10, #{ endpoint: 1 }),
        zcl::read("genPowerCfg", ["batteryPercentageRemaining"], #{ endpoint: 1 }),
        // PIR313 measures on endpoint 3, PIR313-E on 2
        zcl::computed(|meta| measurements(if meta.device.model_id == "PIR313" { 3 } else { 2 })),
        zcl::set_power_source("Battery"),
    ],
});
