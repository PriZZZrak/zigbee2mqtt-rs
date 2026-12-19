// Tuya BLE-YL01 — Smart WiFi Zigbee chlorine meter
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "BLE-YL01").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_v1jqz5cy" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_d9mzkhoq" },
    ],
    model: "BLE-YL01",
    vendor: "Tuya",
    description: "Smart WiFi Zigbee chlorine meter",
    white_label: [
        #{ vendor: "Tuya", model: "YK-S03", description: "Smart pH and Chlorine Tester for Swimming Pool", fingerprint: [#{ manufacturer_name: "_TZE200_d9mzkhoq" }] },
        #{ vendor: "Tuya", model: "YY-1099L" },
    ],

    exposes: [
        e::numeric("tds", access::STATE).with_unit("ppm").with_description("Total Dissolved Solids"),
        e::temperature(),
        e::battery(),
        e::numeric("ph", access::STATE).with_unit("pH").with_description("pH value, if the pH value is lower than 6.5, it means that the water quality is too acidic and has impurities, and it is necessary to add disinfectant water for disinfection"),
        e::numeric("ec", access::STATE).with_unit("µS/cm").with_description("Electrical conductivity"),
        e::numeric("orp", access::STATE).with_unit("mV").with_description("Oxidation Reduction Potential value. If the ORP value is above 850mv, it means that the disinfectant has been added too much, and it is necessary to add water or change the water for neutralization. If the ORP value is below 487mv, it means that too little disinfectant has been added and the pool needs to be disinfected again"),
        e::numeric("free_chlorine", access::STATE).with_unit("mg/L").with_description("Free chlorine value. The water in the swimming pool should be between 6.5-8ph and ORP should be between 487-840mv, and the chlorine value will be displayed normally. Chlorine will not be displayed if either value is out of range"),
        e::numeric("ph_max", access::STATE_SET).with_unit("pH").with_description("pH maximal value").with_value_min(0).with_value_max(140),
        e::numeric("ph_min", access::STATE_SET).with_unit("pH").with_description("pH minimal value").with_value_min(0).with_value_max(140),
        e::numeric("ec_max", access::STATE_SET).with_unit("µS/cm").with_description("Electrical Conductivity maximal value").with_value_min(0).with_value_max(20000),
        e::numeric("ec_min", access::STATE_SET).with_unit("µS/cm").with_description("Electrical Conductivity minimal value").with_value_min(0).with_value_max(20000),
        e::numeric("orp_max", access::STATE_SET).with_unit("mV").with_description("Oxidation Reduction Potential maximal value").with_value_min(0).with_value_max(1200),
        e::numeric("orp_min", access::STATE_SET).with_unit("mV").with_description("Oxidation Reduction Potential minimal value").with_value_min(0).with_value_max(1200),
        e::numeric("free_chlorine_max", access::STATE_SET).with_unit("mg/L").with_description("Free Chlorine maximal value").with_value_min(0).with_value_max(40),
        e::numeric("free_chlorine_min", access::STATE_SET).with_unit("mg/L").with_description("Free Chlorine minimal value").with_value_min(0).with_value_max(40),
        e::numeric("salinity", access::STATE).with_unit("ppm").with_description("Salt value"),
        e::numeric("backlightvalue", access::STATE_SET).with_unit("gg").with_description("Backlight Value").with_value_min(0).with_value_max(1),
    ],

    extend: [
        tuya::base(#{ dp: true, query_on_device_announce: true, query_interval_seconds: 600 }),
        tuya::datapoints([
            [1, "tds", "raw"],
            [2, "temperature", "divideBy10"],
            [7, "battery", "raw"],
            [10, "ph", #{ from: |v, meta| if v > 99 { v / 100.0 } else { v / 10.0 } }],
            [11, "ec", "raw"],
            [101, "orp", "raw"],
            [102, "free_chlorine", "divideBy10"],
            [105, "backlightvalue", "raw"],
            [106, "ph_max", "raw"],
            [107, "ph_min", "raw"],
            [108, "ec_max", "raw"],
            [109, "ec_min", "raw"],
            [110, "orp_max", "raw"],
            [111, "orp_min", "raw"],
            [112, "free_chlorine_max", "raw"],
            [113, "free_chlorine_min", "raw"],
            [117, "salinity", "raw"],
        ]),
        // Set backlight every 30 mins, otherwise the device stops updating.
        // https://github.com/Koenkk/zigbee2mqtt/issues/23946#issuecomment-3176121660
        extend(#{ poll: #{ interval: 1800, actions: [
            tuya::send_dp(105, tuya::DP_VALUE, 0, #{ seq: 1 }),
            zcl::wait(2000),
            tuya::send_dp(105, tuya::DP_VALUE, 0, #{ seq: 0 }),
        ] } }),
    ],
});
