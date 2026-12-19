// Tuya JM-TRH-ZGB-V1 — Temperature & humidity sensor with clock
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "JM-TRH-ZGB-V1").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_whkgqxse" },
    ],
    model: "JM-TRH-ZGB-V1",
    vendor: "Tuya",
    description: "Temperature & humidity sensor with clock",

    exposes: [
        e::temperature(),
        e::humidity(),
        e::battery(),
        e::numeric("temperature_report_interval", access::STATE_SET).with_unit("min").with_description("Temperature Report interval").with_value_min(5).with_value_max(60).with_value_step(5),
        e::enum_("temperature_unit_convert", access::STATE_SET, ["celsius", "fahrenheit"]).with_description("Current display unit"),
        e::enum_("temperature_alarm", access::STATE, ["canceled", "lower_alarm", "upper_alarm"]).with_description("Temperature alarm status"),
        e::numeric("max_temperature", access::STATE_SET).with_unit("°C").with_description("Alarm temperature max").with_value_min(-20).with_value_max(60),
        e::numeric("min_temperature", access::STATE_SET).with_unit("°C").with_description("Alarm temperature min").with_value_min(-20).with_value_max(60),
        e::enum_("humidity_alarm", access::STATE, ["canceled", "lower_alarm", "upper_alarm"]).with_description("Humidity alarm status"),
        e::numeric("max_humidity", access::STATE_SET).with_unit("%").with_description("Alarm humidity max").with_value_min(0).with_value_max(100),
        e::numeric("min_humidity", access::STATE_SET).with_unit("%").with_description("Alarm humidity min").with_value_min(0).with_value_max(100),
    ],

    from_zigbee: [tuya::fz_nous_lcd_sensor()],
    to_zigbee: [tuya::tz_nous_lcd_sensor()],

    extend: [
        tuya::base(#{ force_time_updates: true, bind_basic_on_configure: true, time_start: "1970" }),
    ],
});
