// Woox R7060 — Smart garden irrigation control
// Port of the zigbee-herdsman-converters definition (src/devices/woox.ts, "R7060").
// legacy.fz.woox_R7060 in Rhai: the first datapoint of a commandActiveStatusReport.

device(#{
    fingerprint: [
        #{ model_id: "TS0101", manufacturer_name: "_TZ3210_eymunffl" },
    ],
    model: "R7060",
    vendor: "Woox",
    description: "Smart garden irrigation control",
    disable_default_response: true,

    exposes: [
        e::switch_(),
        e::battery(),
    ],

    from_zigbee: [
        fz::on_off(),
        #{ cluster: "manuSpecificTuya", types: ["commandActiveStatusReport"],
           convert: |msg, meta| {
               let dp_value = msg.data.dpValues[0];
               let value = tuya::dp_value(dp_value);
               switch dp_value.dp {
                   // dataPoints.wooxSwitch
                   102 => #{ state: if value == 2 { "OFF" } else { "ON" } },
                   101 => #{ battery: value },
               }
           } },
    ],
    to_zigbee: [tz::on_off()],

    extend: [
        tuya::base(),
    ],
});
