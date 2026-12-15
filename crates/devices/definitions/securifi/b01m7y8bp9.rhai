// Securifi B01M7Y8BP9 — Almond Click multi-function button
// Port of the zigbee-herdsman-converters definition (src/devices/securifi.ts, "B01M7Y8BP9").
//
// `almond_click` ignores the duplicated presses the button sends within 100 ms of the last
// published one (kept per endpoint).

fn fz_almond_click() {
    #{
        cluster: "ssIasAce",
        types: ["commandArm"],
        convert: |msg, meta| {
            let action = switch msg.data.armmode {
                3 => "single",
                0 => "double",
                2 => "long",
                _ => (),
            };
            let key = "since_" + msg.endpoint;
            let now = date_now();
            if now - store_get(meta, key, 0) > 100 && action != () {
                store_put(meta, key, now);
                return #{ action: action };
            }
        },
    }
}

device(#{
    zigbee_model: ["ZB2-BU01"],
    model: "B01M7Y8BP9",
    vendor: "Securifi",
    description: "Almond Click multi-function button",

    exposes: [e::action(["single", "double", "long"])],

    from_zigbee: [fz_almond_click()],
});
