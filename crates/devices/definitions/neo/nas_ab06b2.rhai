// NEO NAS-AB06B2 — Outdoor solar alarm
// Port of the zigbee-herdsman-converters definition (src/devices/neo.ts, "NAS-AB06B2").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_nlrfgpny" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_nlrfgpny" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_nlrfgpny" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE2841000000_nlrfgpny" },
    ],
    model: "NAS-AB06B2",
    vendor: "NEO",
    description: "Outdoor solar alarm",

    // `alarm_switch` can become a Home Assistant siren (`homeassistant: {alarm_switch: {type:
    // "siren"}}` in the device's options): the payload a siren takes
    override_ha_discovery_payload: |payload, options| {
        if type_of(payload.command_topic) == "string" && payload.command_topic.ends_with("/set/alarm_switch") {
            payload.command_template = "{{ value }}";
            payload.state_value_template = "{{ value_json.alarm_switch | default('') }}";
            payload.remove("value_template");
            payload.payload_on = "ON";
            payload.payload_off = "OFF";
            payload.support_duration = false;
            payload.support_volume_set = false;
        }
        payload
    },

    exposes: [
        e::enum_("alarm_state", access::STATE, ["alarm_sound", "alarm_light", "alarm_sound_light", "no_alarm"]).with_description("Alarm status"),
        e::binary("alarm_switch", access::STATE_SET, "ON", "OFF").with_description("Enable alarm"),
        e::binary("tamper_alarm_switch", access::STATE_SET, "ON", "OFF").with_description("Enable tamper alarm"),
        e::binary("tamper_alarm", access::STATE, "ON", "OFF").with_description("Indicates whether the device is tampered"),
        e::enum_("alarm_melody", access::STATE_SET, ["melody_1", "melody_2", "melody_3"]).with_description("Alarm sound effect"),
        e::enum_("alarm_mode", access::STATE_SET, ["alarm_sound", "alarm_light", "alarm_sound_light"]).with_description("Alarm mode"),
        e::numeric("alarm_time", access::STATE_SET).with_unit("min").with_description("Alarm duration in minutes").with_value_min(1).with_value_max(60).with_value_step(1),
        e::binary("charging", access::STATE, true, false).with_description("Wired USB-C charging status (solar charging not monitored by hardware)"),
        e::battery(),
    ],

    extend: [
        tuya::base(#{ dp: true, query_on_configure: true, query_on_device_announce: true, query_interval_seconds: 21600 }),
        tuya::datapoints([
            [1, "alarm_state", #{ lookup: #{ "alarm_sound": tuya::enum_(0), "alarm_light": tuya::enum_(1), "alarm_sound_light": tuya::enum_(2), "no_alarm": tuya::enum_(3) } }],
            [13, "alarm_switch", "onOff"],
            [101, "tamper_alarm_switch", "onOff"],
            [20, "tamper_alarm", "onOff"],
            [21, "alarm_melody", #{ lookup: #{ "melody_1": tuya::enum_(0), "melody_2": tuya::enum_(1), "melody_3": tuya::enum_(2) } }],
            [102, "alarm_mode", #{ lookup: #{ "alarm_sound": tuya::enum_(0), "alarm_light": tuya::enum_(1), "alarm_sound_light": tuya::enum_(2) } }],
            [7, "alarm_time", "raw"],
            [6, "charging", "raw"],
            [15, "battery", #{ from: |v| if v == 0 { 100 } else { v } }],
        ]),
    ],
});
