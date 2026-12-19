// Tuya TS0601_wsek35um — Radiator thermostat
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "TS0601_wsek35um").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_wsek35um" },
    ],
    model: "TS0601_wsek35um",
    vendor: "Tuya",
    description: "Radiator thermostat",

    exposes: [
        e::climate().with_local_temperature(access::STATE, "Current temperature measured on the device").with_setpoint("current_heating_setpoint", 5, 30, 0.5, access::STATE_SET),
        e::binary("children_lock", access::STATE, true, false).with_description("Children lock status"),
        e::enum_("mode", access::STATE, ["Off", "Cold", "Night", "Day", "Scheduled"]).with_description("Current mode"),
    ],

    from_zigbee: [
        // mode "Off" comes without a setpoint: it is 5 °C
        #{ cluster: "manuSpecificTuya", types: ["commandDataReport"],
           convert: |msg, meta| {
               for entry in msg.data.dpValues {
                   if entry.dp == 2 {
                       return if !entry.data.is_empty() && entry.data[0] == 0 { #{ current_heating_setpoint: 5 } } else { () };
                   }
               }
           } },
    ],

    extend: [
        tuya::base(#{ time_start: "1970" }),
        tuya::datapoints([
            [2, "mode", #{ lookup: #{ "Off": 0, "Cold": 1, "Night": 2, "Day": 3, "Scheduled": 4 } }],
            [4, "current_heating_setpoint", "divideBy10"],
            [5, "local_temperature", "divideBy10"],
            [7, "children_lock", #{ from: |v, meta| v == true }],
        ]),
    ],
});
