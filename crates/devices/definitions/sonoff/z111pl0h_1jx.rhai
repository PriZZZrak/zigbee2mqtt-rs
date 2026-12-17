// SONOFF Z111PL0H-1JX — Smart Plug
// Port of the zigbee-herdsman-converters definition (src/devices/sonoff.ts).

device(#{
    zigbee_model: ["Z111PL0H-1JX"],
    model: "Z111PL0H-1JX",
    vendor: "SONOFF",
    description: "Smart Plug",
    white_label: [
        #{ vendor: "Woolley", model: "SA-028-1" },
    ],
    extend: [on_off(#{ power_on_behavior: false }), force_power_source("Mains (single phase)")],
});
