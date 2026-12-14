// Somfy 1871154 — Ysia 5 channel blinds remote
// Port of the zigbee-herdsman-converters definition (src/devices/somfy.ts, "1871154").

device(#{
    zigbee_model: ["Ysia 5 HP Zigbee", "Ysia 5 Zigbee Europe"],
    model: "1871154",
    vendor: "Somfy",
    description: "Ysia 5 channel blinds remote",
    white_label: [
        #{ vendor: "Somfy", model: "1871158", description: "Ysia 5 channel blinds remote", fingerprint: [#{ model_id: "Ysia 5 Zigbee Europe" }] },
    ],

    extend: [
        device_endpoints(#{ endpoints: [["1", 1], ["2", 2], ["3", 3], ["4", 4], ["5", 5], ["232", 232]] }),
        battery(),
        commands_on_off(#{ endpoint_names: ["1", "2", "3", "4", "5"] }),
        commands_window_covering(#{ endpoint_names: ["1", "2", "3", "4", "5"] }),
    ],
});
