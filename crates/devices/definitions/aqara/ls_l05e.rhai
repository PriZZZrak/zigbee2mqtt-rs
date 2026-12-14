// Aqara LS-L05E — LED strip T2
// Port of the zigbee-herdsman-converters definition (src/devices/lumi.ts, "LS-L05E").

device(#{
    zigbee_model: ["lumi.models.4447_6212"],
    model: "LS-L05E",
    vendor: "Aqara",
    description: "LED strip T2",
    ota: true,

    extend: [
        identify(),
        light(#{ color_temp: #{ range: [111, 500] }, color: #{ modes: ["xy", "hs"] } }),
        lumi::zigbee_ota(),
    ],
});
