// Tuya TS0601_illuminance_temperature_humidity_sensor_1 — Illuminance, temperature & humidity sensor
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "TS0601_illuminance_temperature_humidity_sensor_1").
// legacy.fz.tuya_illuminance_temperature_humidity_sensor in Rhai: the first datapoint of a message.

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_vzqtvljm" },
    ],
    model: "TS0601_illuminance_temperature_humidity_sensor_1",
    vendor: "Tuya",
    description: "Illuminance, temperature & humidity sensor",

    exposes: [
        e::temperature(),
        e::humidity(),
        e::illuminance(),
        e::battery(),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataReport", "commandDataResponse"],
           convert: |msg, meta| {
               let dp_value = msg.data.dpValues[0];
               let value = tuya::dp_value(dp_value);
               switch dp_value.dp {
                   8 => #{ temperature: value / 10.0 },
                   9 => #{ humidity: value },
                   3 => #{ battery: value },
                   7 => #{ illuminance: value },
               }
           } },
    ],
});
