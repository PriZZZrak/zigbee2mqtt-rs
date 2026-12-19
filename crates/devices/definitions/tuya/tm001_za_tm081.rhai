// Tuya TM001-ZA/TM081 — Door and window sensor
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "TM001-ZA/TM081").
// legacy.fz.tm081 in Rhai: the first datapoint of a message.

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_kltffuzl" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_fwoorn8y" },
    ],
    model: "TM001-ZA/TM081",
    vendor: "Tuya",
    description: "Door and window sensor",

    exposes: [
        e::contact(),
        e::battery(),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataReport"],
           convert: |msg, meta| {
               let dp_value = msg.data.dpValues[0];
               let value = tuya::dp_value(dp_value);
               switch dp_value.dp {
                   1 => #{ contact: value != true },
                   2 => #{ battery: value },
               }
           } },
    ],
});
