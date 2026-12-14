// ShinaSystem CCM-300-WZ — SiHAS smart plug
// Port of the zigbee-herdsman-converters definition (src/devices/shinasystem.ts, "CCM-300-WZ").

device(#{
    zigbee_model: ["CCM-300-WZ"],
    model: "CCM-300-WZ",
    vendor: "ShinaSystem",
    description: "SiHAS smart plug",

    extend: [
        on_off(#{ power_on_behavior: false }),
        electricity_meter(#{ cluster: "metering" }),
    ],
});
