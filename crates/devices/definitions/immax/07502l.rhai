// Immax 07502L — 4 in 1 multi sensor
// Port of the zigbee-herdsman-converters definition (src/devices/immax.ts, "07502L").

device(#{
    fingerprint: [
        #{ model_id: "TS0202", manufacturer_name: "_TZ3210_jijr1sss" },
        #{ model_id: "TS0202", manufacturer_name: "_TZ3210_m3mxv66l" },
    ],
    model: "07502L",
    vendor: "Immax",
    description: "4 in 1 multi sensor",

    exposes: [
        e::occupancy(),
        e::tamper(),
        e::battery(),
        e::temperature(),
        e::humidity(),
        e::numeric("reporting_time", access::STATE_SET).with_description("Reporting interval in minutes").with_value_min(0).with_value_max(1440),
        e::numeric("temperature_calibration", access::STATE_SET).with_description("Temperature calibration").with_value_min(-20).with_value_max(20),
        e::numeric("humidity_calibration", access::STATE_SET).with_description("Humidity calibration").with_value_min(-50).with_value_max(50),
        e::numeric("illuminance_calibration", access::STATE_SET).with_description("Illuminance calibration").with_value_min(-10000).with_value_max(10000),
        e::binary("pir_enable", access::STATE_SET, true, false).with_description("Enable PIR sensor"),
        e::binary("led_enable", access::STATE_SET, true, false).with_description("Enabled LED"),
        e::binary("reporting_enable", access::STATE_SET, true, false).with_description("Enabled reporting"),
        e::enum_("sensitivity", access::STATE_SET, ["low", "medium", "high"]).with_description("PIR sensor sensitivity"),
        e::enum_("keep_time", access::STATE_SET, ["0", "30", "60", "120", "240"]).with_description("PIR keep time in seconds"),
    ],

    from_zigbee: [fz::battery(), tuya::fz_zb003x(), tuya::fz_zb003x_attr(), tuya::fz_zb003x_occupancy()],
    to_zigbee: [tuya::tz_zb003x()],

    extend: [
        illuminance(),
    ],
});
