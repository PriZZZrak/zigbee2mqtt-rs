// EFEKTA EFEKTA_TH_Combo — Smart device with internal and external temperature and humidity sensor.
// Port of the zigbee-herdsman-converters definition (src/devices/efekta.ts, "EFEKTA_TH_Combo").

device(#{
    zigbee_model: ["EFEKTA_TH_Combo"],
    model: "EFEKTA_TH_Combo",
    vendor: "EFEKTA",
    description: "Smart device with internal and external temperature and humidity sensor.",

    extend: [
        identify(),
        device_endpoints(#{ endpoints: [["1", 1], ["2", 2]] }),
        numeric(#{ name: "temperature", cluster: "msTemperatureMeasurement", attribute: "measuredValue", reporting: #{ min: 30, max: 1800, change: 10 }, description: "Temperature measured by the built-in sensor", unit: "°C", scale: 100, access: "STATE", endpoint_names: ["1"] }),
        numeric(#{ name: "humidity", cluster: "msRelativeHumidity", attribute: "measuredValue", reporting: #{ min: 30, max: 1800, change: 10 }, description: "Humidity measured by the built-in sensor", unit: "%", scale: 100, access: "STATE", endpoint_names: ["1"] }),
        numeric(#{ name: "dew_point", unit: "°C", cluster: "msTemperatureMeasurement", attribute: #{ id: 833, type: 41 }, description: "Dew point calculated from built-in sensor data", scale: 100, access: "STATE", homeassistant: #{ "name": "Dew point" } }),
        numeric(#{ name: "air_enthalpy", unit: "kJ/kg", cluster: "msTemperatureMeasurement", attribute: #{ id: 835, type: 41 }, description: "Air enthalpy derived from built-in sensor", scale: 100, access: "STATE" }),
        numeric(#{ name: "vpd", unit: "kPa", cluster: "msTemperatureMeasurement", attribute: #{ id: 832, type: 41 }, description: "Vapor Pressure Deficit (VPD) from built-in sensor", scale: 100, access: "STATE" }),
        numeric(#{ name: "temperature", cluster: "msTemperatureMeasurement", attribute: "measuredValue", reporting: #{ min: 30, max: 1800, change: 10 }, description: "Temperature measured by the external sensor", unit: "°C", scale: 100, access: "STATE", endpoint_names: ["2"] }),
        enum_lookup(#{ endpoint_name: "2", name: "resolution", lookup: [["9 bit", 9], ["10 bit", 10], ["11 bit", 11], ["12 bit", 12]], cluster: "msTemperatureMeasurement", attribute: #{ id: 1312, type: 32 }, description: "Set Bit resolution DS18B20", access: "STATE_SET" }),
        battery(#{ percentage: true, low_status: true, voltage: true, percentage_reporting: true, voltage_reporting: true, percentage_reporting_config: #{ min: 3600, max: 21600, change: 1 }, voltage_reporting_config: #{ min: 3600, max: 21600, change: 1 } }),
        numeric(#{ name: "reading_interval", unit: "sec", value_min: 10, value_max: 360, cluster: "genPowerCfg", attribute: #{ id: 513, type: 33 }, description: "Sensor reading interval in seconds (default: 30s)", access: "STATE_SET" }),
        binary(#{ name: "smart_sleep", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "genPowerCfg", attribute: #{ id: 534, type: 16 }, description: "Enable Smart Sleep mode (wake up every 7 seconds)", access: "STATE_SET" }),
        numeric(#{ name: "uptime", unit: "Hours", cluster: "genTime", attribute: "standardTime", description: "Device uptime in hours", access: "STATE" }),
        binary(#{ name: "config_report_enable", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "genPowerCfg", attribute: #{ id: 629, type: 16 }, description: "Enable/disable reporting according to the configured intervals", access: "STATE_SET" }),
        binary(#{ name: "comparison_previous_data", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "genPowerCfg", attribute: #{ id: 517, type: 16 }, description: "Enable comparison with previous sensor readings before reporting", access: "STATE_SET" }),
        binary(#{ endpoint_name: "1", name: "enable_temperature", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "msTemperatureMeasurement", attribute: #{ id: 544, type: 16 }, description: "Enable temperature monitoring and control logic for built-in sensor", access: "STATE_SET" }),
        binary(#{ endpoint_name: "1", name: "invert_logic_temperature", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "msTemperatureMeasurement", attribute: #{ id: 549, type: 16 }, description: "Invert the logic for temperature control (e.g., for heating/cooling modes for built-in sensor)", access: "STATE_SET" }),
        numeric(#{ endpoint_names: ["1"], name: "high_temperature", unit: "°C", value_min: -40, value_max: 90, cluster: "msTemperatureMeasurement", attribute: #{ id: 545, type: 41 }, description: "High temperature threshold for control actions for built-in sensor", access: "STATE_SET" }),
        numeric(#{ endpoint_names: ["1"], name: "low_temperature", unit: "°C", value_min: -40, value_max: 90, cluster: "msTemperatureMeasurement", attribute: #{ id: 546, type: 41 }, description: "Low temperature threshold for control actions for built-in sensor", access: "STATE_SET" }),
        binary(#{ endpoint_name: "2", name: "enable_temperature", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "msTemperatureMeasurement", attribute: #{ id: 544, type: 16 }, description: "Enable temperature monitoring and control logic for external sensor", access: "STATE_SET" }),
        binary(#{ endpoint_name: "2", name: "invert_logic_temperature", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "msTemperatureMeasurement", attribute: #{ id: 549, type: 16 }, description: "Invert the logic for temperature control (e.g., for heating/cooling modes) for external sensor", access: "STATE_SET" }),
        numeric(#{ endpoint_names: ["2"], name: "high_temperature", unit: "°C", value_min: -40, value_max: 90, cluster: "msTemperatureMeasurement", attribute: #{ id: 545, type: 41 }, description: "High temperature threshold for control actions for external sensor", access: "STATE_SET" }),
        numeric(#{ endpoint_names: ["2"], name: "low_temperature", unit: "°C", value_min: -40, value_max: 90, cluster: "msTemperatureMeasurement", attribute: #{ id: 546, type: 41 }, description: "Low temperature threshold for control actions for external sensor", access: "STATE_SET" }),
        binary(#{ name: "enable_humidity", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "msRelativeHumidity", attribute: #{ id: 544, type: 16 }, description: "Enable humidity monitoring and control logic for built-in sensor", access: "STATE_SET" }),
        binary(#{ name: "invert_logic_humidity", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "msRelativeHumidity", attribute: #{ id: 549, type: 16 }, description: "Invert the logic for humidity control (e.g., for humidifier/dehumidifier modes for built-in sensor)", access: "STATE_SET" }),
        numeric(#{ name: "high_humidity", unit: "%", value_min: 0, value_max: 99, cluster: "msRelativeHumidity", attribute: #{ id: 545, type: 41 }, description: "High humidity threshold for control actions for built-in sensor", access: "STATE_SET" }),
        numeric(#{ name: "low_humidity", unit: "%", value_min: 0, value_max: 99, cluster: "msRelativeHumidity", attribute: #{ id: 546, type: 41 }, description: "Low humidity threshold for control actions for built-in sensor", access: "STATE_SET" }),
    ],
});
