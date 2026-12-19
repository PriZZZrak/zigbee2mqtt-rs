// Aqara TH-S04D — Climate Sensor W100
// Port of the zigbee-herdsman-converters definition (src/devices/lumi.ts, "TH-S04D").

device(#{
    zigbee_model: ["lumi.sensor_ht.agl001"],
    model: "TH-S04D",
    vendor: "Aqara",
    description: "Climate Sensor W100",
    ota: true,

    options: [
        e::numeric("min_target_temp", access::STATE_SET).with_unit("°C").with_description("Minimum target temperature for the thermostat (default: 5°C)").with_category("config").with_value_min(-20).with_value_max(60).with_value_step(0.5),
        e::numeric("max_target_temp", access::STATE_SET).with_unit("°C").with_description("Maximum target temperature for the thermostat (default: 30°C)").with_category("config").with_value_min(-20).with_value_max(60).with_value_step(0.5),
    ],

    exposes: [
        e::binary("thermostat_mode", access::ALL, "ON", "OFF").with_description("ON: Enables thermostat mode, buttons send encrypted payloads, and the middle line is displayed. OFF: Disables thermostat mode, buttons send actions, and the middle line is hidden."),
        e::enum_("action", access::STATE, ["W100_PMTSD_request"]).with_description("PMTSD request sent by the W100 via the 08000844 sequence").with_category("diagnostic"),
        e::battery(),
    ],

    from_zigbee: [
        lumi::fz_specific(),
        lumi::w100_specific(),
        lumi::fz_w100_temperature(),
    ],
    to_zigbee: [
        lumi::tz_w100_pmtsd(),
        lumi::tz_w100_mode(),
    ],

    extend: [
        lumi::manu_specific_cluster(),
        lumi::w100_thermostat(),
        lumi::zigbee_ota(),
        temperature(#{ reporting: #{ min: 1, max: 3600, change: 1 } }),
        humidity(#{ reporting: #{ min: 1, max: 3600, change: 1 } }),
        lumi::external_sensor(),
        device_endpoints(#{ endpoints: [["plus", 1], ["center", 2], ["minus", 3]] }),
        action_enum_lookup(#{ action_lookup: [["hold", 0], ["single", 1], ["double", 2], ["release", 255]], cluster: "genMultistateInput", attribute: "presentValue", endpoint_names: ["plus", "center", "minus"] }),
        binary(#{ name: "auto_hide_middle_line", cluster: "manuSpecificLumi", attribute: #{ id: 371, type: 16 }, value_on: [true, 0], value_off: [false, 1], description: "Applies only when thermostat mode is enabled. True: Hides the middle line after 30 seconds of inactivity. False: Always displays the middle line.", access: "ALL", entity_category: "config", manufacturer_code: 4447, reporting: false }),
        numeric(#{ name: "high_temperature", value_min: 26, value_max: 60, value_step: 0.5, scale: 100, unit: "°C", cluster: "manuSpecificLumi", attribute: #{ id: 359, type: 41 }, description: "High temperature alert", entity_category: "config", manufacturer_code: 4447 }),
        numeric(#{ name: "low_temperature", value_min: -20, value_max: 20, value_step: 0.5, scale: 100, unit: "°C", cluster: "manuSpecificLumi", attribute: #{ id: 358, type: 41 }, description: "Low temperature alert", entity_category: "config", manufacturer_code: 4447 }),
        numeric(#{ name: "high_humidity", value_min: 65, value_max: 100, value_step: 1, scale: 100, unit: "%", cluster: "manuSpecificLumi", attribute: #{ id: 366, type: 41 }, description: "High humidity alert", entity_category: "config", manufacturer_code: 4447 }),
        numeric(#{ name: "low_humidity", value_min: 0, value_max: 30, value_step: 1, scale: 100, unit: "%", cluster: "manuSpecificLumi", attribute: #{ id: 365, type: 41 }, description: "Low humidity alert", entity_category: "config", manufacturer_code: 4447 }),
        enum_lookup(#{ name: "sampling", lookup: [["low", 1], ["standard", 2], ["high", 3], ["custom", 4]], cluster: "manuSpecificLumi", attribute: #{ id: 368, type: 32 }, description: "Temperature and Humidity sampling settings", entity_category: "config", manufacturer_code: 4447 }),
        numeric(#{ name: "period", value_min: 0.5, value_max: 600, value_step: 0.5, scale: 1000, unit: "sec", cluster: "manuSpecificLumi", attribute: #{ id: 354, type: 35 }, description: "Sampling period", entity_category: "config", manufacturer_code: 4447 }),
        enum_lookup(#{ name: "temp_report_mode", lookup: [["no", 0], ["threshold", 1], ["period", 2], ["threshold_period", 3]], cluster: "manuSpecificLumi", attribute: #{ id: 357, type: 32 }, description: "Temperature reporting mode", entity_category: "config", manufacturer_code: 4447 }),
        numeric(#{ name: "temp_period", value_min: 1, value_max: 600, value_step: 1, scale: 1000, unit: "sec", cluster: "manuSpecificLumi", attribute: #{ id: 355, type: 35 }, description: "Temperature reporting period", entity_category: "config", manufacturer_code: 4447 }),
        numeric(#{ name: "temp_threshold", value_min: 0.2, value_max: 3, value_step: 0.1, scale: 100, unit: "°C", cluster: "manuSpecificLumi", attribute: #{ id: 356, type: 33 }, description: "Temperature reporting threshold", entity_category: "config", manufacturer_code: 4447 }),
        enum_lookup(#{ name: "humi_report_mode", lookup: [["no", 0], ["threshold", 1], ["period", 2], ["threshold_period", 3]], cluster: "manuSpecificLumi", attribute: #{ id: 364, type: 32 }, description: "Humidity reporting mode", entity_category: "config", manufacturer_code: 4447 }),
        numeric(#{ name: "humi_period", value_min: 1, value_max: 600, value_step: 1, scale: 1000, unit: "sec", cluster: "manuSpecificLumi", attribute: #{ id: 362, type: 35 }, description: "Humidity reporting period", entity_category: "config", manufacturer_code: 4447 }),
        numeric(#{ name: "humi_threshold", value_min: 2, value_max: 10, value_step: 0.5, scale: 100, unit: "%", cluster: "manuSpecificLumi", attribute: #{ id: 363, type: 33 }, description: "Humidity reporting threshold", entity_category: "config", manufacturer_code: 4447 }),
        identify(),
    ],

    configure: [
        // the thermostat is off until the user switches it on
        lumi::w100_configure_mode(),
        zcl::bind("manuSpecificLumi", #{ endpoint: 1 }),
        zcl::read("manuSpecificLumi", [0x0172], #{ endpoint: 1, manufacturer_code: lumi::MANUFACTURER_CODE }),
    ],
});
