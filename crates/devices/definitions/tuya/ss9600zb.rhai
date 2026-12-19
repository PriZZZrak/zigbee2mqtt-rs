// Tuya SS9600ZB — 6 gang remote
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "SS9600ZB").
// legacy.fz.tuya_remote in Rhai.

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_2m38mh6k" },
    ],
    model: "SS9600ZB",
    vendor: "Tuya",
    description: "6 gang remote",

    exposes: [
        e::battery(),
        e::action(["1_single", "1_double", "1_hold", "2_single", "2_double", "2_hold", "3_single", "3_double", "3_hold", "4_single", "4_double", "4_hold", "5_single", "5_double", "5_hold", "6_single", "6_double", "6_hold"]),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataResponse", "commandDataReport"],
           convert: |msg, meta| {
               let clicks = #{ "0": "single", "1": "double", "2": "hold" };
               let result = #{};
               for dp_value in msg.data.dpValues {
                   let value = tuya::dp_value(dp_value);
                   if dp_value.dp == 10 {
                       result.battery = value;
                   } else {
                       // `${buttonMapping[dp]}_${clickMapping[value]}`: "undefined" outside the lookups
                       let button = if dp_value.dp >= 1 && dp_value.dp <= 6 { `${dp_value.dp}` } else { "undefined" };
                       let click = clicks[`${value}`] ?? "undefined";
                       result.action = `${button}_${click}`;
                   }
               }
               result
           } },
    ],
});
