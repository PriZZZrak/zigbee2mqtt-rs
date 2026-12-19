// Tuya TS0601_temperature_humidity_sensor_1 — Temperature & humidity sensor
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "TS0601_temperature_humidity_sensor_1").
// legacy.fz.tuya_temperature_humidity_sensor in Rhai: the first datapoint of a message.

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_bq5c8xfe" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_bjawzodf" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_qyflbnbj" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_44af8vyi" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_zl1kmjqx" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_qyflbnbj" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_qyflbnbj" },
    ],
    model: "TS0601_temperature_humidity_sensor_1",
    vendor: "Tuya",
    description: "Temperature & humidity sensor",

    exposes: |device, options| {
        let exposes = [
            e::temperature(),
            e::humidity(),
            e::battery(),
        ];
        if device.manufacturer_name in ["_TZE200_qyflbnbj", "_TZE204_qyflbnbj", "_TZE284_qyflbnbj"] {
            exposes += [
                e::battery_low(),
                e::enum_("battery_level", access::STATE, ["low", "middle", "high"]).with_description("Battery level state"),
            ];
        }
        exposes
    },

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataReport", "commandDataResponse"],
           convert: |msg, meta| {
               let dp_value = msg.data.dpValues[0];
               let value = tuya::dp_value(dp_value);
               switch dp_value.dp {
                   1 => #{ temperature: (if value > 0x2000 { value - 0xffff } else { value }) / 10.0 },
                   2 => {
                       let divisor = if meta.device.manufacturer_name in ["_TZE200_bjawzodf", "_TZE200_zl1kmjqx"] { 10.0 } else { 1 };
                       #{ humidity: value / divisor }
                   }
                   3 => {
                       let result = #{};
                       let level = #{ "0": "low", "1": "middle", "2": "high" }[`${value}`];
                       if level != () { result.battery_level = level; }
                       result.battery_low = value == 0;
                       result
                   }
                   4 => #{ battery: value },
               }
           } },
    ],
});
