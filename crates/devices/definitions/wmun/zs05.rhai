// WMUN ZS05 — Universal smart IR remote control on batteries
// Port of the zigbee-herdsman-converters definition (src/devices/wmun.ts, "ZS05").

device(#{
    fingerprint: [
        #{ model_id: "TS1201", manufacturer_name: "_TZ3290_u9xac5rv" },
        #{ model_id: "TS1201", manufacturer_name: "_TZ3290_lidgqyzu" },
    ],
    model: "ZS05",
    vendor: "WMUN",
    description: "Universal smart IR remote control on batteries",

    exposes: [
        e::binary("learn_ir_code", access::SET, "ON", "OFF").with_description("Turn on to learn a new IR code, turn off to stop learning").with_homeassistant(#{ "type": "button" }),
        e::text("learned_ir_code", access::STATE).with_description("The IR code learned by device"),
        e::text("learned_ir_timings", access::STATE).with_description("The IR timings learned by device").with_homeassistant(#{ "type": "infrared", "schema": "receiver", "valueTemplate": "{{ value_json.learned_ir_timings | default(None) | tojson }}" }),
        e::text("ir_code_to_send", access::SET).with_description("The IR code or timings to send by device"),
        e::text("ir_emitter", access::SET).with_description("The IR code or timings to send by device").with_homeassistant(#{ "type": "infrared", "schema": "emitter", "valueTemplate": () }),
    ],

    from_zigbee: [zosung::fz_send_ir_code_00(), zosung::fz_send_ir_code_01(), zosung::fz_send_ir_code_02(), zosung::fz_send_ir_code_03(), zosung::fz_send_ir_code_04(), zosung::fz_send_ir_code_05()],
    to_zigbee: [zosung::tz_ir_code_to_send(), zosung::tz_learn_ir_code()],

    extend: [
        zosung::ir_transmit_cluster(),
        zosung::ir_control_cluster(),
        battery(),
    ],
});
