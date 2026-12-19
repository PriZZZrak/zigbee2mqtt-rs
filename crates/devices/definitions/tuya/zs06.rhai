// Tuya ZS06 — Universal smart IR remote control
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "ZS06").

device(#{
    zigbee_model: ["TS1201"],
    fingerprint: [
        #{ model_id: "TS1201", manufacturer_name: "_TZ3290_rlkmy85q4pzoxobl" },
        #{ model_id: "TS1201", manufacturer_name: "_TZ3290_gnl5a6a5xvql7c2a" },
        #{ model_id: "TS1201", manufacturer_name: "_TZ3290_jxvzqatwgsaqzx1u" },
        #{ model_id: "TS1201", manufacturer_name: "_TZ3290_lypnqvlem5eq1ree" },
        #{ model_id: "TS1201", manufacturer_name: "_TZ3290_yac64inudpovoaba" },
        #{ model_id: "TS1201", manufacturer_name: "_TZ3290_uc8lwbi2" },
        #{ model_id: "TS1201", manufacturer_name: "_TZ3290_8xzb2ghn" },
        #{ model_id: "TS1201", manufacturer_name: "_TZ3290_s6ezpa3j" },
        #{ model_id: "TS1201", manufacturer_name: "_TZ3290_acv1iuslxi3shaaj" },
    ],
    model: "ZS06",
    vendor: "Tuya",
    description: "Universal smart IR remote control",
    white_label: [
        #{ vendor: "Tuya", model: "UFO-R4Z", description: "Universal smart IR remote control", fingerprint: [#{ manufacturer_name: "_TZ3290_rlkmy85q4pzoxobl" }, #{ manufacturer_name: "_TZ3290_gnl5a6a5xvql7c2a" }] },
        #{ vendor: "QA", model: "QAIRZPRO", description: "Infrared hub pro", fingerprint: [#{ manufacturer_name: "_TZ3290_jxvzqatwgsaqzx1u" }, #{ manufacturer_name: "_TZ3290_lypnqvlem5eq1ree" }] },
        #{ vendor: "QA", model: "QAIRZM2", description: "Zigbee smart IR remote control", fingerprint: [#{ manufacturer_name: "_TZ3290_yac64inudpovoaba" }] },
        #{ vendor: "Zemismart", model: "ZM-18-USB", description: "Universal smart IR remote control", fingerprint: [#{ manufacturer_name: "_TZ3290_uc8lwbi2" }] },
        #{ vendor: "Zemismart", model: "ZXMIR-02", description: "Universal smart IR remote control", fingerprint: [#{ manufacturer_name: "_TZ3290_8xzb2ghn" }] },
        #{ vendor: "Ekaza", model: "EKAT-T304Z", description: "Universal smart IR remote control", fingerprint: [#{ manufacturer_name: "_TZ3290_s6ezpa3j" }] },
        #{ vendor: "Aubess", model: "ZXZIR-02", description: "Universal smart IR remote control", fingerprint: [#{ manufacturer_name: "_TZ3290_acv1iuslxi3shaaj" }] },
    ],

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
    ],
});
