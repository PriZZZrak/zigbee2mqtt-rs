// Müller Licht MLI-404011/MLI-404049 — Tint remote control
// Port of the zigbee-herdsman-converters definition (src/devices/muller_licht.ts,
// "MLI-404011/MLI-404049").
//
// `tint404011_move_to_color_temp` keeps the last colour temperature per endpoint to tell the
// direction of the change; `tint_scene` turns a genBasic write of 0x4005 into `scene_<n>`.

fn fz_move_to_color_temp() {
    #{
        cluster: "lightingColorCtrl",
        types: ["commandMoveToColorTemp"],
        convert: |msg, meta| {
            // The remote has an internal state so store the last action in order to
            // determine the direction of the color temperature change.
            let key = "last_color_temp_" + msg.endpoint;
            let temp = msg.data.colortemp;
            let last = store_get(meta, key, temp);
            store_put(meta, key, temp);
            let direction = "down";
            if last > temp {
                direction = "up";
            } else if last < temp {
                direction = "down";
            } else if temp == 370 || temp == 555 {
                // The remote goes up to 370 in steps and emits 555 on down button hold.
                direction = "down";
            } else if temp == 153 {
                direction = "up";
            }
            let payload = #{
                action: postfix_with_endpoint_name("color_temperature_move", msg, meta),
                action_color_temperature: temp,
                action_transition_time: msg.data.transtime,
                action_color_temperature_direction: direction,
            };
            add_action_group(payload, msg);
            payload
        },
    }
}

fn fz_tint_scene() {
    #{
        cluster: "genBasic",
        types: ["write"],
        convert: |msg, meta| {
            let payload = #{ action: `scene_${msg.data["16389"]}` };
            add_action_group(payload, msg);
            payload
        },
    }
}

device(#{
    fingerprint: [#{ manufacturer_name: "_TZ3000_bdbb0fon" }],
    zigbee_model: ["ZBT-Remote-ALL-RGBW", "TS1001"],
    model: "MLI-404011/MLI-404049",
    vendor: "Müller Licht",
    description: "Tint remote control",

    exposes: [
        e::action([
            "on", "off", "brightness_step_up", "brightness_step_down", "brightness_move_up",
            "brightness_move_down", "brightness_stop", "color_temperature_move", "color_move",
            "scene_1", "scene_2", "scene_3", "scene_4", "scene_5", "scene_6",
        ]),
        e::numeric("action_group", access::STATE).with_description("Group where the action was triggered on"),
    ],

    from_zigbee: [
        fz::command_on(),
        fz::command_off(),
        fz::command_toggle(),
        fz::command_step(),
        fz_move_to_color_temp(),
        fz::command_move_to_color(),
        fz_tint_scene(),
        fz::command_stop(),
        fz::command_move(),
    ],
});
