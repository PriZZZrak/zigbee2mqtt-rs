// Namron 4512793 — Simplify 6-button remote with battery
// Port of the zigbee-herdsman-converters definition (src/devices/namron.ts, "4512793"):
// fzLocal.namronSimplifyRemote. It publishes each action on its own (`publish`), so it is a
// responder here: `zcl::publish_before` publishes them in order before the message's (empty)
// payload. The last hold is kept in the store, to release it when the firmware sends an empty
// action after a hold.

device(#{
    zigbee_model: ["4512793", "4512794"],
    model: "4512793",
    vendor: "Namron",
    description: "Simplify 6-button remote with battery",
    ota: true,

    extend: [
        battery(),
        custom_cluster("namronPrivateE004", 0xe004, #{}),
    ],

    // the actions come from the responder
    from_zigbee: [#{ cluster: "namronPrivateE004", types: ["raw"], convert: |msg, meta| () }],

    responders: [#{
        cluster: "namronPrivateE004",
        types: ["raw"],
        respond: |msg, meta| {
            // parseNamronBytes: the frame's bytes; the button and the action are the last two
            let bytes = msg.data.raw;
            if bytes.len() < 2 { return []; }
            let button = bytes[bytes.len() - 2];
            let kind = switch bytes[bytes.len() - 1] { 0 => "press", 1 => "release", 2 => "hold", _ => () };
            let base = `button_${((button - 1) / 2.0).floor().to_int() + 1}_${if button % 2 == 1 { "up" } else { "down" }}_`;
            let publish = |action| zcl::publish_before(#{ action: action });
            if kind == () {
                let last_hold = store_get(meta, "namron_simplify_lastHold");
                if type_of(last_hold) == "string" && last_hold.ends_with("_hold") {
                    let release = last_hold;
                    release.replace("_hold", "_release");
                    store_put(meta, "namron_simplify_lastHold", ());
                    return [publish.call(release)];
                }
                return [];
            }
            if kind == "hold" {
                store_put(meta, "namron_simplify_lastHold", `${base}hold`);
                return [publish.call(`${base}hold`)];
            }
            if kind == "release" {
                return [publish.call(`${base}press`), publish.call(`${base}release`)];
            }
            [publish.call(`${base}press`)]
        },
    }],

    exposes: [
        e::action([
            "button_1_up_press", "button_1_up_hold", "button_1_up_release",
            "button_1_down_press", "button_1_down_hold", "button_1_down_release",
            "button_2_up_press", "button_2_up_hold", "button_2_up_release",
            "button_2_down_press", "button_2_down_hold", "button_2_down_release",
            "button_3_up_press", "button_3_up_hold", "button_3_up_release",
            "button_3_down_press", "button_3_down_hold", "button_3_down_release",
        ]),
    ],
});
