// Lincukoo G08A-Z20T — Smart sound and light siren with night light
// Port of the zigbee-herdsman-converters definition (src/devices/lincukoo.ts, "G08A-Z20T").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_euszleja" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_euszleja" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE28C1000000_euszleja" },
    ],
    model: "G08A-Z20T",
    vendor: "Lincukoo",
    description: "Smart sound and light siren with night light",

    exposes: [
        e::enum_("alarm_mode", access::STATE_SET, ["sound_alarm", "light_alarm", "sound_light_alarm", "disable_alarm"]).with_description("Alarm output mode: sound only / light only / sound + light / disabled"),
        e::enum_("alarm_state", access::STATE_SET, ["alarm", "normal"]).with_description("alarm status"),
        e::enum_("alarm_volume", access::STATE_SET, ["low", "middle", "high"]).with_description("Alarm volume"),
        e::enum_("alarm_ringtone", access::STATE_SET, ["ringtone_1", "ringtone_2", "ringtone_3"]).with_description("alarm ringtone"),
        e::numeric("alarm_time", access::STATE_SET).with_unit("times").with_description("Alarm repeat count").with_value_min(0).with_value_max(100).with_value_step(1),
        e::binary("mute", access::STATE_SET, "ON", "OFF").with_description("Mute the siren"),
        e::enum_("play_ringtone", access::STATE_SET, ["warning_smoke_detected", "warning_gas_leak_detected", "warning_carbon_monoxide_detected", "warning_methane_detected", "fall_detected", "abnormal_heart_rate", "door_opened", "water_leak_detected", "motion_detected", "vibration_detected", "high_temperature", "low_temperature", "high_humidity", "low_humidity", "soil_dry", "high_liquid_level", "low_liquid_level", "poor_water_quality", "high_noise", "high_pressure", "high_pm25_level", "high_carbon_dioxide", "high_formaldehyde", "high_voc_level", "power_on", "power_off", "light_on", "light_off", "water_valve_open", "water_valve_closed", "curtain_open", "curtain_closed"]).with_label("Voice prompt").with_description("Play a voice prompt"),
        e::binary("night_light_mode", access::STATE_SET, "auto", "off").with_description("AUTO = on when any motion is detected, OFF = aways off"),
        e::enum_("night_light_brightness", access::STATE_SET, ["low", "middle", "high"]).with_description("Night light brightness"),
        e::numeric("presence_hold_time", access::STATE_SET).with_unit("s").with_description("Time the night light stays on after presence is gone").with_value_min(5).with_value_max(60).with_value_step(5),
    ],

    extend: [
        tuya::base(),
        tuya::datapoints([
            [1, "alarm_state", #{ lookup: #{ "alarm": tuya::enum_(0), "normal": tuya::enum_(1) } }],
            [5, "alarm_volume", #{ lookup: #{ "low": tuya::enum_(0), "middle": tuya::enum_(1), "high": tuya::enum_(2) } }],
            [7, "alarm_time", "raw"],
            [16, "mute", "onOff"],
            [19, "alarm_mode", #{ lookup: #{ "sound_alarm": tuya::enum_(0), "light_alarm": tuya::enum_(1), "sound_light_alarm": tuya::enum_(2), "disable_alarm": tuya::enum_(3) } }],
            [21, "alarm_ringtone", #{ lookup: #{ "ringtone_1": tuya::enum_(0), "ringtone_2": tuya::enum_(1), "ringtone_3": tuya::enum_(2) } }],
            [23, "night_light_mode", #{ lookup: #{ "off": tuya::enum_(0), "auto": tuya::enum_(1) } }],
            [101, "night_light_brightness", #{ lookup: #{ "low": tuya::enum_(0), "middle": tuya::enum_(1), "high": tuya::enum_(2) } }],
            [103, "presence_hold_time", "raw"],
            [104, "play_ringtone", #{ lookup: #{ "warning_smoke_detected": tuya::enum_(0), "warning_gas_leak_detected": tuya::enum_(1), "warning_carbon_monoxide_detected": tuya::enum_(2), "warning_methane_detected": tuya::enum_(3), "fall_detected": tuya::enum_(4), "abnormal_heart_rate": tuya::enum_(5), "door_opened": tuya::enum_(6), "water_leak_detected": tuya::enum_(7), "motion_detected": tuya::enum_(8), "vibration_detected": tuya::enum_(9), "high_temperature": tuya::enum_(10), "low_temperature": tuya::enum_(11), "high_humidity": tuya::enum_(12), "low_humidity": tuya::enum_(13), "soil_dry": tuya::enum_(14), "high_liquid_level": tuya::enum_(15), "low_liquid_level": tuya::enum_(16), "poor_water_quality": tuya::enum_(17), "high_noise": tuya::enum_(18), "high_pressure": tuya::enum_(19), "high_pm25_level": tuya::enum_(20), "high_carbon_dioxide": tuya::enum_(21), "high_formaldehyde": tuya::enum_(22), "high_voc_level": tuya::enum_(23), "power_on": tuya::enum_(24), "power_off": tuya::enum_(25), "light_on": tuya::enum_(26), "light_off": tuya::enum_(27), "water_valve_open": tuya::enum_(28), "water_valve_closed": tuya::enum_(29), "curtain_open": tuya::enum_(30), "curtain_closed": tuya::enum_(31) } }],
        ]),
    ],
});
