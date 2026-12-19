// Fantem ZB003-X — 4 in 1 multi sensor
// Port of the zigbee-herdsman-converters definition (src/devices/fantem.ts, "ZB003-X").

device(#{
    fingerprint: [
        #{ model_id: "TS0202", manufacturer_name: "_TZ3210_0aqbrnts" },
        #{ model_id: "TS0202", manufacturer_name: "_TZ3210_rxqls8v0" },
        #{ model_id: "TS0202", manufacturer_name: "_TZ3210_zmy9hjay" },
        #{ model_id: "TS0202", manufacturer_name: "_TZ3210_wuhzzfqg" },
        #{ model_id: "TS0202", manufacturer_name: "_TZ3210_ohvnwamm" },
        #{ model_id: "TS0202", manufacturer_name: "_TZ3210_oekbi7o4" },
    ],
    model: "ZB003-X",
    vendor: "Fantem",
    description: "4 in 1 multi sensor",
    white_label: [
        #{ vendor: "EFK", model: "is-thpl-zb", description: "4 in 1 multi sensor", fingerprint: [#{ manufacturer_name: "_TZ3210_0aqbrnts" }, #{ manufacturer_name: "_TZ3210_oekbi7o4" }] },
    ],

    exposes: [
        e::occupancy(),
        e::tamper(),
        e::temperature(),
        e::humidity(),
        e::battery(),
        e::battery_voltage(),
        e::numeric("battery2", access::STATE).with_unit("%").with_description("Remaining battery 2 in %"),
        e::numeric("illuminance_calibration", access::STATE_SET).with_description("Illuminance calibration in lux").with_value_min(-20).with_value_max(20),
        e::numeric("temperature_calibration", access::STATE_SET).with_description("Temperature calibration (-2.0...2.0)").with_value_min(-2).with_value_max(2).with_value_step(0.1),
        e::numeric("humidity_calibration", access::STATE_SET).with_description("Humidity calibration").with_value_min(-15).with_value_max(15),
        e::binary("reporting_enable", access::STATE_SET, true, false).with_description("Enable reporting"),
        e::numeric("reporting_time", access::STATE_SET).with_description("Reporting interval in minutes").with_value_min(0).with_value_max(1440).with_value_step(5),
        e::binary("led_enable", access::STATE_SET, true, false).with_description("Enable LED"),
        e::binary("pir_enable", access::STATE_SET, true, false).with_description("Enable PIR sensor"),
        e::enum_("sensitivity", access::STATE_SET, ["low", "medium", "high"]).with_description("PIR sensor sensitivity"),
        e::enum_("keep_time", access::STATE_SET, ["0", "30", "60", "120", "240", "480"]).with_description("PIR keep time in seconds"),
    ],

    from_zigbee: [fz::battery(), tuya::fz_zb003x(), tuya::fz_zb003x_attr(), tuya::fz_zb003x_occupancy()],
    to_zigbee: [tuya::tz_zb003x()],

    extend: [
        illuminance(),
    ],
});
