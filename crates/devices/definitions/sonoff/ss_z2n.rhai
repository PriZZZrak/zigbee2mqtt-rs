// SONOFF SS-Z2N — Soil temperature and humidity sensor
// Port of the zigbee-herdsman-converters definition (src/devices/sonoff.ts, "SS-Z2N").

// ssZ2nClassifyStatus: a measurement against the comfort thresholds (the minimum and the
// maximum themselves are Normal); () when one of them isn't a number
fn classify_status(value, min, max) {
    if !is_number(value) || !is_number(min) || !is_number(max) { return (); }
    if value < min { "Low" } else if value > max { "High" } else { "Normal" }
}
// ssZ2nClassifyFrostRisk
fn classify_frost_risk(value, threshold) {
    if !is_number(value) || !is_number(threshold) { return (); }
    if value < threshold { "Risk" } else { "Normal" }
}

// ssZ2nThresholdConvertSet: a comfort threshold that must stay below (above) its pair; a rejected
// value is published and the current one again (400 ms apart, for the frontend's debounce), then
// the request fails
fn threshold_set(attribute, type, status_key, pair_key, measure_key, is_min) {
    |key, value, meta| {
        assert_number(value, key);
        let pair = meta.state[pair_key];
        if is_number(pair) && (if is_min { value >= pair } else { value <= pair }) {
            let actions = [];
            let current = meta.state[key];
            if is_number(current) {
                let rejected = #{};
                rejected[key] = value;
                let restored = #{};
                restored[key] = current;
                actions = [zcl::publish_state(rejected), zcl::wait(400), zcl::publish_state(restored)];
            }
            let relation = if is_min { "lower" } else { "higher" };
            actions.push(zcl::fail(`invalid threshold (${key} must be ${relation} than ${pair_key})`));
            return #{ actions: actions, state: #{} };
        }
        let status = if is_min { classify_status(meta.state[measure_key], value, pair) } else { classify_status(meta.state[measure_key], pair, value) };
        let state = #{};
        state[key] = value;
        if status != () { state[status_key] = status; }
        #{ actions: [zcl::write("customClusterEwelink", attribute, type, math_round(value * 100))], state: state }
    }
}

// ssZ2nFrostThresholdConvertSet: the frost protection threshold and the frost risk it gives
fn frost_threshold_set() {
    |key, value, meta| {
        assert_number(value, key);
        let status = classify_frost_risk(meta.state.temperature, value);
        let state = #{};
        state[key] = value;
        if status != () { state.frost_risk_status = status; }
        #{ actions: [zcl::write("customClusterEwelink", "frostProtectionTemperature", "int16", math_round(value * 100))], state: state }
    }
}

// The derived statuses, recomputed on every report: |measured value / 100, state| -> status map
fn status_from(cluster, f) {
    extend(#{ from_zigbee: [#{ cluster: cluster, types: ["attributeReport", "readResponse"], convert: |msg, meta| {
        let v = msg.data.measuredValue;
        if !is_number(v) { return (); }
        f.call(v / 100.0, meta.state)
    } }] })
}

device(#{
    zigbee_model: ["SS-Z2N"],
    model: "SS-Z2N",
    vendor: "SONOFF",
    description: "Soil temperature and humidity sensor",
    ota: true,

    extend: [
        custom_cluster("customClusterEwelink", 64529, #{ "temperatureUnits": #{ id: 7, type: 33, write: true }, "temperatureCalibration": #{ id: 8195, type: 41, write: true }, "humidityCalibration": #{ id: 8196, type: 41, write: true }, "measureInterval": #{ id: 8237, type: 33, write: true }, "temperatureMaxInHour": #{ id: 8200, type: 41 }, "temperatureMinInHour": #{ id: 8201, type: 41 }, "temperatureAverInHour": #{ id: 8202, type: 41 }, "humidityMaxInHour": #{ id: 8203, type: 33 }, "humidityMinInHour": #{ id: 8204, type: 33 }, "humidityAverInHour": #{ id: 8205, type: 33 }, "comfortTemperatureMax": #{ id: 3, type: 41, write: true }, "comfortTemperatureMin": #{ id: 4, type: 41, write: true }, "comfortHumidityMin": #{ id: 5, type: 33, write: true }, "comfortHumidityMax": #{ id: 6, type: 33, write: true }, "frostProtectionTemperature": #{ id: 24578, type: 41, write: true }, "temperatureThresholdEnable": #{ id: 8234, type: 32, write: true }, "humidityThresholdEnable": #{ id: 8235, type: 32, write: true }, "frostThresholdEnable": #{ id: 8236, type: 32, write: true } }, #{ commands: #{ "refreshMeasurements": #{ id: 0, parameters: [] } } }),
        extend(#{ exposes: [e::enum_("refresh_measurements", access::SET, ["refresh"]).with_description("Click Refresh to take new soil temperature and moisture measurements. The device will report the latest readings once the measurements are complete.")], to_zigbee: [#{ key: ["refresh_measurements"], convert_set: |key, value, meta| #{ actions: [zcl::command("customClusterEwelink", "refreshMeasurements", #{})], state: #{ refresh_measurements: value } } }] }),
        battery(#{ percentage_reporting_config: #{ min: 1620, max: 1740, change: 2 } }),
        temperature(#{ value_min: -20, value_max: 60, reporting: #{ min: 120, max: 3600, change: 100 } }),
        numeric(#{ name: "soil_moisture", cluster: "msSoilMoisture", attribute: "measuredValue", reporting: #{ min: 120, max: 3600, change: 300 }, description: "Measured soil moisture value", unit: "%", scale: 100, access: "STATE_GET", value_min: 0, value_max: 100 }),
        bind_cluster(#{ cluster: "genPollCtrl", cluster_type: "input" }),
        numeric(#{ name: "temperature_calibration", cluster: "customClusterEwelink", attribute: "temperatureCalibration", entity_category: "config", description: "Offset to add/subtract to the reported temperature.", value_min: -10, value_max: 10, scale: 100, value_step: 0.1, unit: "°C" }),
        numeric(#{ name: "humidity_calibration", cluster: "customClusterEwelink", attribute: "humidityCalibration", entity_category: "config", description: "Offset added to or subtracted from the reported soil moisture value.", value_min: -100, value_max: 100, scale: 100, value_step: 1, unit: "%" }),
        enum_lookup(#{ name: "measure_interval", lookup: [["2_min", 0], ["5_min", 1], ["15_min", 2], ["30_min", 3], ["1_hour", 4], ["2_hours", 5]], cluster: "customClusterEwelink", attribute: "measureInterval", entity_category: "config", description: "Set the interval for scheduled measurements and reports. Default: 5 minutes." }),
        numeric(#{ name: "comfort_temperature_min", homeassistant: #{ "name": "Comfort temperature min" }, cluster: "customClusterEwelink", attribute: "comfortTemperatureMin", entity_category: "config", description: "Soil temperature below this value is classified as low. Default: 8 °C.", value_min: -20, value_max: 60, value_step: 1, scale: 100, unit: "°C", tz_convert_set: threshold_set("comfortTemperatureMin", "int16", "temperature_status", "comfort_temperature_max", "temperature", true) }),
        numeric(#{ name: "comfort_temperature_max", homeassistant: #{ "name": "Comfort temperature max" }, cluster: "customClusterEwelink", attribute: "comfortTemperatureMax", entity_category: "config", description: "Soil temperature above this value is classified as high. Default: 32 °C.", value_min: -20, value_max: 60, value_step: 1, scale: 100, unit: "°C", tz_convert_set: threshold_set("comfortTemperatureMax", "int16", "temperature_status", "comfort_temperature_min", "temperature", false) }),
        without_from_zigbee(enum_lookup(#{ name: "temperature_status", cluster: "msTemperatureMeasurement", attribute: "measuredValue", lookup: [["Low", 0], ["Normal", 1], ["High", 2]], access: "STATE", label: "Soil temperature status", description: "Current soil temperature status based on the configured temperature thresholds." })),
        status_from("msTemperatureMeasurement", |v, state| { let s = classify_status(v, state.comfort_temperature_min, state.comfort_temperature_max); if s == () { () } else { #{ temperature_status: s } } }),
        numeric(#{ name: "comfort_humidity_min", cluster: "customClusterEwelink", attribute: "comfortHumidityMin", entity_category: "config", description: "Soil moisture below this value is classified as low. Default: 15%.", value_min: 1, value_max: 99, value_step: 1, scale: 100, unit: "%", tz_convert_set: threshold_set("comfortHumidityMin", "uint16", "humidity_status", "comfort_humidity_max", "soil_moisture", true) }),
        numeric(#{ name: "comfort_humidity_max", cluster: "customClusterEwelink", attribute: "comfortHumidityMax", entity_category: "config", description: "Soil moisture above this value is classified as high. Default: 30%.", value_min: 1, value_max: 99, value_step: 1, scale: 100, unit: "%", tz_convert_set: threshold_set("comfortHumidityMax", "uint16", "humidity_status", "comfort_humidity_min", "soil_moisture", false) }),
        without_from_zigbee(enum_lookup(#{ name: "humidity_status", cluster: "msSoilMoisture", attribute: "measuredValue", lookup: [["Low", 0], ["Normal", 1], ["High", 2]], access: "STATE", label: "Soil moisture status", description: "Current soil moisture status based on the configured moisture thresholds." })),
        status_from("msSoilMoisture", |v, state| { let s = classify_status(v, state.comfort_humidity_min, state.comfort_humidity_max); if s == () { () } else { #{ humidity_status: s } } }),
        numeric(#{ name: "frost_protection_temperature", cluster: "customClusterEwelink", attribute: "frostProtectionTemperature", entity_category: "config", description: "Soil temperature below this value indicates a risk of frost. Default: 5 °C.", value_min: -10, value_max: 20, value_step: 1, scale: 100, unit: "°C", tz_convert_set: frost_threshold_set() }),
        without_from_zigbee(enum_lookup(#{ name: "frost_risk_status", cluster: "msTemperatureMeasurement", attribute: "measuredValue", lookup: [["Risk", 0], ["Normal", 1]], access: "STATE", label: "Frost risk status", description: "Current frost risk status based on the configured frost risk temperature threshold." })),
        status_from("msTemperatureMeasurement", |v, state| { let s = classify_frost_risk(v, state.frost_protection_temperature); if s == () { () } else { #{ frost_risk_status: s } } }),
        binary(#{ name: "temperature_threshold_enable", cluster: "customClusterEwelink", attribute: "temperatureThresholdEnable", entity_category: "config", description: "Enables/disables the temperature threshold alarm. Note: wake up the device by pressing the button on the back before changing this value.", value_on: ["ON", 1], value_off: ["OFF", 0] }),
        binary(#{ name: "humidity_threshold_enable", cluster: "customClusterEwelink", attribute: "humidityThresholdEnable", entity_category: "config", description: "Enables/disables the humidity threshold alarm. Note: wake up the device by pressing the button on the back before changing this value.", value_on: ["ON", 1], value_off: ["OFF", 0] }),
        binary(#{ name: "frost_threshold_enable", cluster: "customClusterEwelink", attribute: "frostThresholdEnable", entity_category: "config", description: "Enables/disables the frost protection threshold alarm. Note: wake up the device by pressing the button on the back before changing this value.", value_on: ["ON", 1], value_off: ["OFF", 0] }),
        numeric(#{ name: "temperature_max_in_hour", cluster: "customClusterEwelink", attribute: "temperatureMaxInHour", description: "Maximum temperature recorded in the last hour", access: "STATE_GET", scale: 100, unit: "°C" }),
        numeric(#{ name: "temperature_min_in_hour", cluster: "customClusterEwelink", attribute: "temperatureMinInHour", description: "Minimum temperature recorded in the last hour", access: "STATE_GET", scale: 100, unit: "°C" }),
        numeric(#{ name: "temperature_aver_in_hour", cluster: "customClusterEwelink", attribute: "temperatureAverInHour", description: "Average temperature recorded in the last hour", access: "STATE_GET", scale: 100, unit: "°C" }),
        numeric(#{ name: "humidity_max_in_hour", cluster: "customClusterEwelink", attribute: "humidityMaxInHour", description: "Maximum humidity recorded in the last hour", access: "STATE_GET", scale: 100, unit: "%" }),
        numeric(#{ name: "humidity_min_in_hour", cluster: "customClusterEwelink", attribute: "humidityMinInHour", description: "Minimum humidity recorded in the last hour", access: "STATE_GET", scale: 100, unit: "%" }),
        numeric(#{ name: "humidity_aver_in_hour", cluster: "customClusterEwelink", attribute: "humidityAverInHour", description: "Average humidity recorded in the last hour", access: "STATE_GET", scale: 100, unit: "%" }),
    ],
});
