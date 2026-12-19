// Aqara ZNYB01LM — Smart bathroom heater T1
// Port of the zigbee-herdsman-converters definition (src/devices/lumi.ts, "ZNYB01LM").

device(#{
    zigbee_model: ["lumi.bhf_light.acn001"],
    model: "ZNYB01LM",
    vendor: "Aqara",
    description: "Smart bathroom heater T1",
    ota: true,

    extend: [
        lumi::manu_specific_cluster(),
        lumi::zigbee_ota(),
        identify(),
        light(#{ effect: false, power_on_behavior: false, color_temp: #{ range: [153, 370] } }),
        lumi::bathroom_heater_t1(),
    ],
});
