// Aqara LS-L08D — LED downlight T2 RGB CCT
// Port of the zigbee-herdsman-converters definition (src/devices/lumi.ts, "LS-L08D").

device(#{
    zigbee_model: ["lumi.models.4447_6213"],
    model: "LS-L08D",
    vendor: "Aqara",
    description: "LED downlight T2 RGB CCT",
    white_label: [
        #{ vendor: "Aqara", model: "LS-L08E" },
    ],
    ota: true,

    extend: [
        identify(),
        light(#{ color_temp: #{ range: [111, 500] }, color: #{ modes: ["xy", "hs"] } }),
        lumi::zigbee_ota(),
    ],
});
