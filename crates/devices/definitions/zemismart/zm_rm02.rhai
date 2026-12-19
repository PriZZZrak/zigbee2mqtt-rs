// Zemismart ZM-RM02 — Smart 6 key scene switch
// Port of the zigbee-herdsman-converters definition (src/devices/zemismart.ts, "ZM-RM02").
// legacy.fz.ZMRM02 in Rhai: the first datapoint of a message.

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_zqtiam4u" },
    ],
    model: "ZM-RM02",
    vendor: "Zemismart",
    description: "Smart 6 key scene switch",

    exposes: [
        e::battery(),
        e::action(["button_1_hold", "button_1_single", "button_1_double", "button_2_hold", "button_2_single", "button_2_double", "button_3_hold", "button_3_single", "button_3_double", "button_4_hold", "button_4_single", "button_4_double", "button_5_hold", "button_5_single", "button_5_double", "button_6_hold", "button_6_single", "button_6_double"]),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataResponse", "commandDataReport"],
           convert: |msg, meta| {
               let dp_value = msg.data.dpValues[0];
               let value = tuya::dp_value(dp_value);
               if dp_value.dp == 10 { return #{ battery: value }; }
               // `button_${dp}_${lookup[value]}`, "undefined" for another value
               let action = switch value { 0 => "single", 1 => "double", 2 => "hold", _ => "undefined" };
               #{ action: `button_${dp_value.dp}_${action}` }
           } },
    ],

    extend: [
        tuya::base(),
    ],
});
