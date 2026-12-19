// Tuya DCR-CO — Smart air box (carbon monoxide)
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "DCR-CO").
// legacy.fz.tuya_CO in Rhai: the first datapoint of a message (legacy `firstDpValue`).

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_7bztmfm1" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_7bztmfm1" },
    ],
    model: "DCR-CO",
    vendor: "Tuya",
    description: "Smart air box (carbon monoxide)",

    exposes: [
        e::binary("carbon_monoxide", access::STATE, "ON", "OFF").with_description("Indicates if CO (carbon monoxide) is detected"),
        e::numeric("co", access::STATE).with_label("CO").with_unit("ppm").with_description("The measured CO (carbon monoxide) value"),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataReport", "commandDataResponse"],
           convert: |msg, meta| {
               let dp_value = msg.data.dpValues[0];
               let value = tuya::dp_value(dp_value);
               switch dp_value.dp {
                   2 => #{ co: value / 100.0 },
                   1 => #{ carbon_monoxide: if js_truthy(value) { "OFF" } else { "ON" } },
               }
           } },
    ],
});
