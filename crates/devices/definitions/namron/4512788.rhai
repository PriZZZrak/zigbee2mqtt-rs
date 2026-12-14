// Namron 4512788 — Zigbee smart plug dimmer 150W
// Port of the zigbee-herdsman-converters definition (src/devices/namron.ts, "4512788").

device(#{
    zigbee_model: ["4512788"],
    fingerprint: [
        #{ model_id: "D726-ZG", manufacturer_name: "HZC" },
    ],
    model: "4512788",
    vendor: "Namron",
    description: "Zigbee smart plug dimmer 150W",
    ota: true,

    extend: [
        light(#{ effect: false, configure_reporting: true, level_config: #{ features: ["on_level", "execute_if_off"] } }),
        electricity_meter(#{ power: #{ multiplier: 1, divisor: 10 }, voltage: #{ multiplier: 1, divisor: 10 }, current: #{ multiplier: 1, divisor: 100 }, energy: #{ multiplier: 1, divisor: 100 } }),
        numeric(#{ name: "dimming_speed", cluster: "genLevelCtrl", attribute: "defaultMoveRate", description: "Default move rate used when dimming.", value_min: 1, value_max: 10, access: "ALL", entity_category: "config" }),
        enum_lookup(#{ name: "dimmer_mode", cluster: "genLevelCtrl", attribute: #{ id: 45056, type: 48 }, description: "Dimmer type: trailing edge (RC) or leading edge (RL).", lookup: [["trailing_edge", 0], ["leading_edge", 1]], access: "ALL", entity_category: "config" }),
    ],
});
