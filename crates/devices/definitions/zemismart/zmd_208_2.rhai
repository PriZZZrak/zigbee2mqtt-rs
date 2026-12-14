// Zemismart ZMD-208-2 — Zigbee screen dimmer switch 2 gang
// Port of the zigbee-herdsman-converters definition (src/devices/zemismart.ts, "ZMD-208-2").

// zmd208ScreenName: the name of a gang on the screen, NUL terminated latin1 in a raw datapoint
fn screen_name(dp, endpoint, gang) {
    tuya::dp_handlers(#{
        name: "name",
        dp: dp,
        type: 0,
        endpoint: endpoint,
        expose: e::text("name", access::STATE_SET).with_description(`Name shown on the screen for gang ${gang}`),
        to: |v, meta| {
            let text = js_string(v);
            let printable = text.len() >= 1 && text.len() <= 12;
            for c in text {
                let n = c.to_int();
                if n < 0x20 || n > 0x7e { printable = false; }
            }
            if !printable { throw "Name must be 1-12 printable ASCII characters"; }
            buffer::from_latin1(text) + [0]
        },
        from: |v, meta| {
            let end = v.index_of(0);
            let bytes = if end < 0 { v } else { v.extract(0, end) };
            bytes.to_latin1()
        },
    })
}

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE28C1000000_gheewd2t" },
    ],
    model: "ZMD-208-2",
    vendor: "Zemismart",
    description: "Zigbee screen dimmer switch 2 gang",

    extend: [
        tuya::magic_packet(),
        device_endpoints(#{ endpoints: [["l1", 1], ["l2", 1]] }),
        tuya::dp_light(#{ state: #{ dp: 1, type: 1, value_on: ["ON", true], value_off: ["OFF", false], skip: "state_on_and_brightness_present" }, brightness: #{ dp: 2, type: 2, scale: [0, 254, 0, 1000] }, endpoint: "l1" }),
        tuya::dp_light(#{ state: #{ dp: 7, type: 1, value_on: ["ON", true], value_off: ["OFF", false], skip: "state_on_and_brightness_present" }, brightness: #{ dp: 8, type: 2, scale: [0, 254, 0, 1000] }, endpoint: "l2" }),
        screen_name(106, "l1", 1),
        screen_name(107, "l2", 2),
    ],
});
