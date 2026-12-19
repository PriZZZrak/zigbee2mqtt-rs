// Tuya XFY-CGQ-ZIGB — Illuminance sensor
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "XFY-CGQ-ZIGB").
// legacy.fz.tuya_illuminance_sensor in Rhai: the first datapoint of a message.

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_yi4jtqq1" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_khx7nnka" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_khx7nnka" },
    ],
    model: "XFY-CGQ-ZIGB",
    vendor: "Tuya",
    description: "Illuminance sensor",

    exposes: [
        e::illuminance(),
        e::enum_("brightness_state", access::STATE, ["low", "middle", "high", "strong"]).with_description("Brightness state"),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataReport", "commandDataResponse"],
           convert: |msg, meta| {
               let dp_value = msg.data.dpValues[0];
               let value = tuya::dp_value(dp_value);
               switch dp_value.dp {
                   1 => {
                       let state = #{ "0": "low", "1": "middle", "2": "high", "3": "strong" }[`${value}`];
                       if state == () { #{} } else { #{ brightness_state: state } }
                   }
                   2 => #{ illuminance: value },
               }
           } },
    ],
});
