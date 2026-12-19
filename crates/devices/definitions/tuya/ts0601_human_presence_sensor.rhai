// Tuya TS0601_human_presence_sensor — Human presence sensor Zigbee
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "TS0601_human_presence_sensor").
// legacy.fz/tz.hpsz in Rhai: the first datapoint of a message.

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_0u3bj3rc" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_v6ossqfy" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_mx6u6l4y" },
    ],
    model: "TS0601_human_presence_sensor",
    vendor: "Tuya",
    description: "Human presence sensor Zigbee",

    exposes: [
        e::binary("presence", access::STATE, true, false).with_description("Indicates whether the device detected presence"),
        e::numeric("duration_of_attendance", access::STATE).with_unit("min").with_description("Shows the presence duration in minutes"),
        e::numeric("duration_of_absence", access::STATE).with_unit("min").with_description("Shows the duration of the absence in minutes"),
        e::binary("led_state", access::STATE_SET, true, false).with_description("Turns the onboard LED on or off"),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataResponse", "commandDataReport"],
           convert: |msg, meta| {
               let dp_value = msg.data.dpValues[0];
               let value = tuya::dp_value(dp_value);
               switch dp_value.dp {
                   1 => #{ presence: value == 1 },
                   101 => #{ duration_of_attendance: value },
                   102 => #{ duration_of_absence: value },
                   103 => #{ led_state: value },
               }
           } },
    ],
    to_zigbee: [
        #{ key: ["led_state"], convert_set: |key, value, meta| tuya::send_dp(103, tuya::DP_BOOL, value) },
    ],

    extend: [
        tuya::base(#{ force_time_updates: true }),
    ],
});
