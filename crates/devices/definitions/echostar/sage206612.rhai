// EchoStar SAGE206612 — SAGE by Hughes doorbell sensor
// Port of the zigbee-herdsman-converters definition (src/devices/echostar.ts, "SAGE206612").
//
// `SAGE206612_state` keeps a list of 28 s timers per endpoint and publishes the action only
// for the first press, or when more than four presses are within 28 s. Its timers only pop
// entries, so the list is the count of presses of the last 28 s: kept here as their times.

fn fz_state() {
    #{
        cluster: "genOnOff",
        types: ["commandOn", "commandOff"],
        convert: |msg, meta| {
            let key = "action_" + msg.endpoint;
            let now = date_now();
            let presses = store_get(meta, key, []).filter(|t| now - t < 28000);
            let count = presses.len();
            presses.push(now);
            store_put(meta, key, presses);
            if count == 0 || count > 4 {
                let lookup = #{ commandOn: "bell1", commandOff: "bell2" };
                return #{ action: lookup[msg.type] };
            }
        },
    }
}

device(#{
    zigbee_model: ["   Bell"],
    model: "SAGE206612",
    vendor: "EchoStar",
    description: "SAGE by Hughes doorbell sensor",

    exposes: [e::battery(), e::action(["bell1", "bell2"])],

    from_zigbee: [fz_state(), fz::battery(#{ voltage_to_percentage: #{ min: 2500, max: 3000 } })],
});
