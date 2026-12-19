// Tuya TS0601_vibration_sensor — Smart vibration sensor
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "TS0601_vibration_sensor").
// legacy.fz.tuya_smart_vibration_sensor in Rhai.

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_kzm5w4iz" },
    ],
    model: "TS0601_vibration_sensor",
    vendor: "Tuya",
    description: "Smart vibration sensor",

    exposes: [
        e::contact(),
        e::battery(),
        e::binary("vibration", access::STATE, true, false).with_description("Indicates whether the device detected vibration"),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataResponse", "commandDataReport"],
           convert: |msg, meta| {
               let result = #{};
               for dp_value in msg.data.dpValues {
                   let value = tuya::dp_value(dp_value);
                   switch dp_value.dp {
                       1 => result.contact = !value,
                       3 => result.battery = value,
                       10 => result.vibration = value != 0 && value != false,
                   }
               }
               result
           } },
    ],
});
