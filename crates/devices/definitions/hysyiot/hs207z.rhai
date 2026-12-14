// HYSYIOT HS207Z — 5-in-1 PIR motion, illuminance, vibration, temperature and humidity sensor
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "HS207Z").

device(#{
    zigbee_model: ["HS207Z"],
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZD200_8sql5jcj" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_8sql5jcj" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_8sql5jcj" },
        #{ model_id: "TS0202", manufacturer_name: "_TZD200_8sql5jcj" },
        #{ model_id: "TS0202", manufacturer_name: "_TZE200_8sql5jcj" },
        #{ model_id: "TS0202", manufacturer_name: "_TZE204_8sql5jcj" },
    ],
    model: "HS207Z",
    vendor: "HYSYIOT",
    description: "5-in-1 PIR motion, illuminance, vibration, temperature and humidity sensor",

    exposes: [
        e::occupancy(),
        e::binary("vibration", access::STATE, true, false).with_description("Indicates whether the device detected vibration"),
        e::illuminance().with_description("Measured illuminance in lux"),
        e::temperature().with_description("Measured temperature"),
        e::humidity(),
        e::battery().with_description("Remaining battery in %"),
        e::battery_low().with_description("Indicates if the battery is low"),
        e::enum_("battery_state", access::STATE, ["low", "middle", "high"]).with_description("Battery level state: low, middle, or high"),
        e::enum_("pir_sensitivity", access::STATE_SET, ["low", "middle", "high"]).with_description("PIR detection sensitivity"),
        e::numeric("pir_delay", access::STATE_SET).with_unit("s").with_description("PIR occupancy detection delay / keep time").with_value_min(30).with_value_max(120).with_value_step(1),
        e::numeric("light_sensor_time", access::STATE_SET).with_description("Light sensor sampling interval").with_value_min(1).with_value_max(60).with_value_step(1),
        e::numeric("temperature_calibration", access::STATE_SET).with_unit("°C").with_description("Temperature calibration offset").with_value_min(-4).with_value_max(4).with_value_step(0.5),
        e::binary("indicator", access::STATE_SET, true, false).with_description("LED indicator light switch"),
        e::numeric("humidity_calibration", access::STATE_SET).with_unit("%").with_description("Humidity calibration offset").with_value_min(-10).with_value_max(10).with_value_step(1),
        e::enum_("temperature_unit", access::STATE_SET, ["celsius", "fahrenheit"]).with_description("Temperature display unit"),
        e::numeric("vibration_sensitivity", access::STATE_SET).with_description("Vibration detection sensitivity").with_value_min(1).with_value_max(50).with_value_step(1),
        e::numeric("vibration_delay", access::STATE_SET).with_unit("s").with_description("Vibration delay recovery time").with_value_min(1).with_value_max(1440).with_value_step(1),
    ],

    from_zigbee: [fz::ias_occupancy_alarm_1(), fz::ias_occupancy_alarm_1_report(), fz::battery()],

    extend: [
        tuya::base(),
        tuya::datapoints([
            [1, "occupancy", "trueFalse0"],
            [3, "battery_state", #{ lookup: #{ "low": tuya::enum_(0), "middle": tuya::enum_(1), "high": tuya::enum_(2) } }],
            [4, "battery", "raw"],
            [9, "pir_sensitivity", #{ lookup: #{ "low": tuya::enum_(0), "middle": tuya::enum_(1), "high": tuya::enum_(2) } }],
            [11, "illuminance", "raw"],
            [12, "pir_delay", "raw"],
            [101, "light_sensor_time", "raw"],
            [102, "vibration", "raw"],
            [106, "temperature_calibration", "divideBy10"],
            [107, "indicator", "raw"],
            [108, "humidity_calibration", "raw"],
            [109, "temperature_unit", #{ lookup: #{ "celsius": tuya::enum_(0), "fahrenheit": tuya::enum_(1) } }],
            [110, "temperature", "divideBy10"],
            [111, "humidity", "raw"],
            [112, "vibration_sensitivity", "raw"],
            [113, "vibration_delay", "raw"],
        ]),
    ],
});
