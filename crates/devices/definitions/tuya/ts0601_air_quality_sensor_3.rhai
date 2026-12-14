// Tuya TS0601_air_quality_sensor_3 — 5-in-1 air quality sensor (CO2, HCHO, VOC, temperature, humidity)
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "TS0601_air_quality_sensor_3").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_vw5ufrvc" },
    ],
    model: "TS0601_air_quality_sensor_3",
    vendor: "Tuya",
    description: "5-in-1 air quality sensor (CO2, HCHO, VOC, temperature, humidity)",

    exposes: [
        e::temperature(),
        e::humidity(),
        e::co2(),
        e::numeric("voc", access::STATE).with_label("VOC").with_unit("ppb").with_description("Measured VOC value"),
        e::numeric("formaldehyd", access::STATE).with_unit("µg/m³").with_description("The measured formaldehyd value"),
    ],

    extend: [
        tuya::base(#{ query_on_configure: true, query_on_device_announce: true }),
        tuya::datapoints([
            [2, "co2", "raw"],
            [18, "temperature", "divideBy10"],
            [19, "humidity", "raw"],
            [21, "voc", "raw"],
            [22, "formaldehyd", "raw"],
        ]),
    ],
});
