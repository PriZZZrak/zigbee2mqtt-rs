// EfektaLab EFEKTA_T2_v3_LR — Temperature smart monitor with two sensors and a signal amplifier, AA batteries
// Port of the zigbee-herdsman-converters definition (src/devices/efekta.ts, "EFEKTA_T2_v3_LR").

device(#{
    zigbee_model: ["EFEKTA_T2_v3_LR"],
    model: "EFEKTA_T2_v3_LR",
    vendor: "EfektaLab",
    description: "Temperature smart monitor with two sensors and a signal amplifier, AA batteries",

    extend: [
        identify(),
        device_endpoints(#{ endpoints: [["1", 1], ["2", 2]] }),
        numeric(#{ name: "temperature", cluster: "msTemperatureMeasurement", attribute: "measuredValue", reporting: #{ min: 30, max: 1800, change: 10 }, description: "Measured temperature value", unit: "°C", scale: 100, access: "STATE", endpoint_names: ["1"] }),
        enum_lookup(#{ endpoint_name: "1", name: "resolution", lookup: [["9 bit", 9], ["10 bit", 10], ["11 bit", 11], ["12 bit", 12]], cluster: "msTemperatureMeasurement", attribute: #{ id: 1312, type: 32 }, description: "Set Bit resolution DS18B20", access: "STATE_SET" }),
        numeric(#{ name: "temperature", cluster: "msTemperatureMeasurement", attribute: "measuredValue", reporting: #{ min: 30, max: 1800, change: 10 }, description: "Measured temperature value", unit: "°C", scale: 100, access: "STATE", endpoint_names: ["2"] }),
        enum_lookup(#{ endpoint_name: "2", name: "resolution", lookup: [["9 bit", 9], ["10 bit", 10], ["11 bit", 11], ["12 bit", 12]], cluster: "msTemperatureMeasurement", attribute: #{ id: 1312, type: 32 }, description: "Set Bit resolution DS18B20", access: "STATE_SET" }),
        battery(#{ percentage: true, low_status: true, voltage: false, percentage_reporting: true, percentage_reporting_config: #{ min: 10, max: 600, change: 1 } }),
        numeric(#{ name: "lifetime", unit: "Hours", cluster: "genTime", attribute: "standardTime", description: "Uptime", scale: 3600, precision: 0, access: "STATE" }),
        numeric(#{ name: "reading_interval", unit: "sec", value_min: 3, value_max: 300, cluster: "genPowerCfg", attribute: #{ id: 513, type: 33 }, description: "Setting the sensor reading interval in seconds, by default 15 seconds", access: "STATE_SET" }),
        binary(#{ name: "smart_sleep", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "genPowerCfg", attribute: #{ id: 534, type: 16 }, description: "Enable Smart Sleep, short wakeup every 7 seconds", access: "STATE_SET" }),
        enum_lookup(#{ name: "tx_radio_power", lookup: [["4dbm", 4], ["19dbm", 19]], cluster: "genPowerCfg", attribute: #{ id: 566, type: 40 }, description: "Set TX Radio Power, dbm", access: "STATE_SET" }),
        binary(#{ name: "config_report_enable", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "genPowerCfg", attribute: #{ id: 629, type: 16 }, description: "Enable reporting based on reporting configuration", access: "STATE_SET" }),
        binary(#{ name: "comparison_previous_data", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "genPowerCfg", attribute: #{ id: 517, type: 16 }, description: "Enable сontrol of comparison with previous data", access: "STATE_SET" }),
        binary(#{ endpoint_name: "1", name: "enable_temperature", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "msTemperatureMeasurement", attribute: #{ id: 544, type: 16 }, description: "Enable Temperature Control", access: "STATE_SET" }),
        binary(#{ endpoint_name: "1", name: "invert_logic_temperature", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "msTemperatureMeasurement", attribute: #{ id: 549, type: 16 }, description: "Invert Logic Temperature Control", access: "STATE_SET" }),
        numeric(#{ endpoint_names: ["1"], name: "high_temperature", unit: "°C", value_min: -40, value_max: 90, cluster: "msTemperatureMeasurement", attribute: #{ id: 545, type: 41 }, description: "Setting High Temperature Border", access: "STATE_SET" }),
        numeric(#{ endpoint_names: ["1"], name: "low_temperature", unit: "°C", value_min: -40, value_max: 90, cluster: "msTemperatureMeasurement", attribute: #{ id: 546, type: 41 }, description: "Setting Low Temperature Border", access: "STATE_SET" }),
        binary(#{ endpoint_name: "2", name: "enable_temperature", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "msTemperatureMeasurement", attribute: #{ id: 544, type: 16 }, description: "Enable Temperature Control", access: "STATE_SET" }),
        binary(#{ endpoint_name: "2", name: "invert_logic_temperature", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "msTemperatureMeasurement", attribute: #{ id: 549, type: 16 }, description: "Invert Logic Temperature Control", access: "STATE_SET" }),
        numeric(#{ endpoint_names: ["2"], name: "high_temperature", unit: "°C", value_min: -40, value_max: 90, cluster: "msTemperatureMeasurement", attribute: #{ id: 545, type: 41 }, description: "Setting High Temperature Border", access: "STATE_SET" }),
        numeric(#{ endpoint_names: ["2"], name: "low_temperature", unit: "°C", value_min: -40, value_max: 90, cluster: "msTemperatureMeasurement", attribute: #{ id: 546, type: 41 }, description: "Setting Low Temperature Border", access: "STATE_SET" }),
    ],
});
