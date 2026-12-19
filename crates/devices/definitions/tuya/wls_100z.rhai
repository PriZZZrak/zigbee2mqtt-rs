// Tuya WLS-100z — Water leak sensor
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "WLS-100z").
// legacy.fz.wls100z_water_leak in Rhai.

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_jthf7vb6" },
    ],
    model: "WLS-100z",
    vendor: "Tuya",
    description: "Water leak sensor",

    exposes: [
        e::battery(),
        e::water_leak(),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataResponse", "commandDataReport"],
           convert: |msg, meta| {
               let result = #{};
               for dp_value in msg.data.dpValues {
                   let value = tuya::dp_value(dp_value);
                   switch dp_value.dp {
                       1 => result.water_leak = value < 1,
                       4 => result.battery = value,
                   }
               }
               result
           } },
    ],

    extend: [
        tuya::base(#{ bind_basic_on_configure: true }),
    ],
});
