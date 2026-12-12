// Fantem ZB006-X — Smart dimmer module
// Port of the zigbee-herdsman-converters definition (src/devices/fantem.ts, "ZB006-X").

device(#{
    fingerprint: [
        #{ model_id: "TS110F", manufacturer_name: "_TZ3210_lfbz816s" },
        #{ model_id: "TS110F", manufacturer_name: "_TZ3210_ebbfkvoy" },
    ],
    model: "ZB006-X",
    vendor: "Fantem",
    description: "Smart dimmer module",
    disable_action_group: true,

    exposes: [
        e::action(["on", "off", "brightness_move_down", "brightness_move_up", "brightness_stop"]),
        e::enum_("control_mode", access::STATE_SET, ["ext_switch", "remote", "both"]).with_description("Control mode"),
        e::enum_("switch_type", access::STATE_SET, ["unknown", "toggle", "momentary", "rotary", "auto_config"]).with_description("External switch type"),
        e::numeric("switch_status", access::STATE).with_description("External switch status").with_value_min(-10000).with_value_max(10000),
        e::enum_("load_detection_mode", access::STATE_SET, ["none", "first_power_on", "every_power_on"]).with_description("Load detection mode"),
        e::enum_("load_type", access::STATE, ["unknown", "resistive_capacitive", "unknown", "detecting"]).with_description("Load type"),
        e::enum_("load_dimmable", access::STATE, ["unknown", "dimmable", "not_dimmable"]).with_description("Load dimmable"),
        e::enum_("power_supply_mode", access::STATE, ["unknown", "no_neutral", "with_neutral"]).with_description("Power supply mode"),
    ],

    from_zigbee: [fz::command_on(), fz::command_off(), fz::command_move(), fz::command_stop(), tuya::fz_zb006x_settings()],
    to_zigbee: [tuya::tz_zb006x_settings()],

    extend: [
        light(#{ configure_reporting: true }),
        tuya::base(#{ force_time_updates: true }),
    ],
});
