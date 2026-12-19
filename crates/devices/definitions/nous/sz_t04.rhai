// Nous SZ-T04 — Temperature and humidity sensor with clock
// Port of the zigbee-herdsman-converters definition (src/devices/nous.ts, "SZ-T04").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_lve3dvpy" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_c7emyjom" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_locansqn" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_qrztc3ev" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_snloy4rw" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_eanjj2pa" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_ydrdfkim" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_locansqn" },
    ],
    model: "SZ-T04",
    vendor: "Nous",
    description: "Temperature and humidity sensor with clock",
    white_label: [
        #{ vendor: "Tuya", model: "TH01Z", description: "Temperature and humidity sensor with clock", fingerprint: [#{ manufacturer_name: "_TZE200_locansqn" }] },
    ],

    exposes: [
        e::temperature(),
        e::humidity(),
        e::battery(),
        e::numeric("temperature_report_interval", access::STATE_SET).with_unit("min").with_description("Temperature Report interval").with_value_min(5).with_value_max(120).with_value_step(5),
        e::numeric("humidity_report_interval", access::STATE_SET).with_unit("min").with_description("Humidity Report interval").with_value_min(5).with_value_max(120).with_value_step(5),
        e::enum_("temperature_unit_convert", access::STATE_SET, ["celsius", "fahrenheit"]).with_description("Current display unit"),
        e::enum_("temperature_alarm", access::STATE, ["canceled", "lower_alarm", "upper_alarm"]).with_description("Temperature alarm status"),
        e::numeric("max_temperature", access::STATE_SET).with_unit("°C").with_description("Alarm temperature max").with_value_min(-20).with_value_max(60),
        e::numeric("min_temperature", access::STATE_SET).with_unit("°C").with_description("Alarm temperature min").with_value_min(-20).with_value_max(60),
        e::numeric("temperature_sensitivity", access::STATE_SET).with_unit("°C").with_description("Temperature sensitivity").with_value_min(0.1).with_value_max(50).with_value_step(0.1),
        e::enum_("humidity_alarm", access::STATE, ["canceled", "lower_alarm", "upper_alarm"]).with_description("Humidity alarm status"),
        e::numeric("max_humidity", access::STATE_SET).with_unit("%").with_description("Alarm humidity max").with_value_min(0).with_value_max(100),
        e::numeric("min_humidity", access::STATE_SET).with_unit("%").with_description("Alarm humidity min").with_value_min(0).with_value_max(100),
        e::numeric("humidity_sensitivity", access::STATE_SET).with_unit("%").with_description("Humidity sensitivity").with_value_min(1).with_value_max(100).with_value_step(1),
    ],

    from_zigbee: [tuya::fz_nous_lcd_sensor()],
    to_zigbee: [tuya::tz_nous_lcd_sensor()],

    extend: [
        tuya::base(#{ force_time_updates: true, time_start: "1970" }),
    ],

    configure: [
        zcl::bind("genBasic", #{ endpoint: 1 }),
    ],
});
