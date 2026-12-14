// Nous E13 — Water leakage or shortage sensor with sound alarm
// Port of the zigbee-herdsman-converters definition (src/devices/nous.ts, "E13").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_1di7ujzp" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_pfbtmgo1" },
    ],
    model: "E13",
    vendor: "Nous",
    description: "Water leakage or shortage sensor with sound alarm",
    white_label: [
        #{ vendor: "Sygonix", model: "W08-Z10T", description: "Water leakage or shortage sensor with sound alarm", fingerprint: [#{ manufacturer_name: "_TZE284_pfbtmgo1" }] },
    ],

    exposes: [
        e::water(),
        e::water_leak().with_description("Indicates whether the device detected a water leak and the buzzer is ringing"),
        e::enum_("alarm_mode", access::STATE_SET, ["water_presence", "water_absence"]).with_description("When to consider a water leak and sound the alarm").with_category("config"),
        e::enum_("ringtone", access::STATE_SET, ["muted", "tone_1", "tone_2", "tone_3"]).with_description("Selected buzzer ringtone for the alarm").with_category("config"),
        e::battery(),
    ],

    extend: [
        tuya::base(),
        tuya::datapoints([
            [1, "water", "trueFalse1"],
            [4, "battery", "raw"],
            [101, "alarm_mode", #{ lookup: #{ "water_presence": tuya::enum_(0), "water_absence": tuya::enum_(1) } }],
            [102, "water_leak", "trueFalse1"],
            [103, "ringtone", #{ lookup: #{ "muted": tuya::enum_(0), "tone_1": tuya::enum_(1), "tone_2": tuya::enum_(2), "tone_3": tuya::enum_(3) } }],
        ]),
    ],
});
