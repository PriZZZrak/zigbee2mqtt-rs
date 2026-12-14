// Aqara LB-L18D — Floor lamp T1
// Port of the zigbee-herdsman-converters definition (src/devices/lumi.ts, "LB-L18D").

device(#{
    zigbee_model: ["lumi.models.4447_6207"],
    model: "LB-L18D",
    vendor: "Aqara",
    description: "Floor lamp T1",
    ota: true,

    extend: [
        identify(),
        light(#{ color_temp: #{ range: [111, 500] }, color: #{ modes: ["xy", "hs"] } }),
        lumi::zigbee_ota(),
    ],
});
