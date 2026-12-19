// Tuya S-LUX-ZB — Light sensor
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "S-LUX-ZB").
// legacy.fz.SLUXZB in Rhai: the first datapoint of a message. herdsman publishes the brightness
// level as low / middle / high while the expose lists LOW / MEDIUM / HIGH; kept as it is.

device(#{
    fingerprint: [
        #{ model_id: "isltm67\u0000", manufacturer_name: "_TYST11_pisltm67" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_pisltm67" },
    ],
    model: "S-LUX-ZB",
    vendor: "Tuya",
    description: "Light sensor",

    exposes: [
        e::battery(),
        e::illuminance(),
        e::enum_("brightness_level", access::STATE, ["LOW", "MEDIUM", "HIGH"]),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataResponse", "commandDataReport"],
           convert: |msg, meta| {
               let dp_value = msg.data.dpValues[0];
               let value = tuya::dp_value(dp_value);
               switch dp_value.dp {
                   2 => #{ illuminance: value },
                   4 => #{ battery: value },
                   1 => {
                       let level = #{ "0": "low", "1": "middle", "2": "high" }[`${value}`];
                       if level == () { #{} } else { #{ brightness_level: level } }
                   }
               }
           } },
    ],

    configure: [
        zcl::bind("genBasic", #{ endpoint: 1 }),
    ],
});
