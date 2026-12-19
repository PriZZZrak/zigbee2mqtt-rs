// Aqara UT-A01E — Floor heating thermostat W500
// Port of the zigbee-herdsman-converters definition (src/devices/lumi.ts, "UT-A01E").

// lumi.w500NtcSensor: the parameters of the NTC floor sensor (firmware 0.0.0_1030).
// - 0x0315 (uint32): the resistance at 25 °C. It is written in kOhm, but after a power cycle the
//   device reports the stored value in Ohm (10 is read back as 10000).
// - 0x0316 only accepts a float32, of which the firmware uses the 2 least significant bytes as an
//   uint16 beta (3950.0 = 0x4576E000 gives a beta of 0xE000 = 57344). After a power cycle the device
//   reports the beta it uses as a whole number.
const R25 = 0x0315;
const BETA = 0x0316;
const PRESET_BETA = 3950;

fn presets() { [["ntc_10k", 10], ["ntc_50k", 50], ["ntc_100k", 100]] }

// w500Ntc.encodeBeta: the float32 closest to the beta that ends with its 16 bits. Whole numbers
// are skipped, they can't be told from the value reported after a power cycle.
fn encode_beta(beta) {
    let bytes = buffer::alloc(4);
    bytes.write_uint16_be(beta, 2);
    let result = ();
    for high in 0x3f80..=0x47ff {
        bytes.write_uint16_be(high, 0);
        let candidate = bytes.read_float_be(0);
        if is_integer(candidate) { continue; }
        if result == () || abs(candidate - beta) < abs(result - beta) { result = candidate; }
    }
    result
}

// w500Ntc.decodeBeta
fn decode_beta(value) {
    if is_integer(value) { return value; }
    let bytes = buffer::alloc(4);
    bytes.write_float_be(value, 0);
    bytes.read_uint16_be(2)
}

// w500Ntc.sensorType
fn sensor_type(r25, beta) {
    for preset in presets() {
        if preset[1] == r25 && (beta == () || beta == global::PRESET_BETA) { return preset[0]; }
    }
    "custom"
}

fn whole_number(value, property, min, max) {
    let number = to_number(value, property);
    if !is_integer(number) || number < min || number > max {
        throw `${property} must be a whole number between ${min} and ${max}, got '${js_string(value)}'`;
    }
    number.to_int()
}

fn parse_r25(value) { whole_number(value, "ntc_r25", 1, 999) }
fn parse_beta(value) { whole_number(value, "ntc_beta", 1000, 9999) }

fn write_r25(r25) { zcl::write("manuSpecificLumi", global::R25, "uint32", r25, #{ manufacturer_code: lumi::MANUFACTURER_CODE }) }
fn write_beta(beta) { zcl::write("manuSpecificLumi", global::BETA, "single", encode_beta(beta), #{ manufacturer_code: lumi::MANUFACTURER_CODE }) }

fn read_ntc() { zcl::read("manuSpecificLumi", [global::R25, global::BETA], #{ manufacturer_code: lumi::MANUFACTURER_CODE }) }

fn set_sensor_type(value, meta) {
    assert_string(value, "ntc_sensor_type");
    let r25 = meta.message.ntc_r25 ?? meta.state.ntc_r25;
    let beta = meta.message.ntc_beta ?? meta.state.ntc_beta;
    let known = value == "custom";
    for preset in presets() {
        if preset[0] == value { known = true; r25 = preset[1]; beta = global::PRESET_BETA; }
    }
    if !known { throw `ntc_sensor_type must be one of: ntc_10k, ntc_50k, ntc_100k, custom, got '${value}'`; }
    if r25 == () || beta == () { throw "Set 'ntc_r25' and 'ntc_beta' to use a custom NTC sensor"; }
    r25 = parse_r25(r25);
    beta = parse_beta(beta);
    #{ actions: [write_r25(r25), write_beta(beta)], state: #{ ntc_sensor_type: sensor_type(r25, beta), ntc_r25: r25, ntc_beta: beta } }
}

fn ntc_sensor() {
    extend(#{
        exposes: [
            e::enum_("ntc_sensor_type", access::ALL, ["ntc_10k", "ntc_50k", "ntc_100k", "custom"])
                .with_description("NTC sensor type (k - kOhm), the presets use a beta of 3950. For other sensors set 'ntc_r25' and 'ntc_beta', the type then becomes custom"),
            e::numeric("ntc_r25", access::ALL).with_unit("kΩ").with_value_min(1).with_value_max(999).with_value_step(1)
                .with_description("Resistance of the NTC sensor at 25 °C (R25) as a whole number of kOhm, e.g. 2 for a 2 kOhm sensor").with_category("config"),
            e::numeric("ntc_beta", access::ALL).with_unit("K").with_value_min(1000).with_value_max(9999).with_value_step(1)
                .with_description("Beta (B) value of the NTC sensor as stated in its datasheet, e.g. 3950").with_category("config"),
        ],
        from_zigbee: [#{
            cluster: "manuSpecificLumi", types: ["attributeReport", "readResponse"],
            convert: |msg, meta| {
                let r25 = msg.data["789"];
                let beta = msg.data["790"];
                let result = #{};
                // Ohm after a power cycle, else kOhm
                if is_number(r25) { result.ntc_r25 = if r25 >= 1000 { r25 / 1000.0 } else { r25 }; }
                if is_number(beta) { result.ntc_beta = decode_beta(beta); }
                if result.is_empty() { return (); }
                result.ntc_sensor_type = sensor_type(result.ntc_r25 ?? meta.state.ntc_r25, result.ntc_beta ?? meta.state.ntc_beta);
                result
            },
        }],
        to_zigbee: [
            #{ key: ["ntc_sensor_type"], convert_set: |key, value, meta| set_sensor_type(value, meta), convert_get: |key, meta| read_ntc() },
            #{ key: ["ntc_r25"],
               convert_set: |key, value, meta| {
                   let r25 = parse_r25(value);
                   #{ actions: [write_r25(r25)], state: #{ ntc_r25: r25, ntc_sensor_type: sensor_type(r25, meta.message.ntc_beta ?? meta.state.ntc_beta) } }
               },
               convert_get: |key, meta| read_ntc() },
            #{ key: ["ntc_beta"],
               convert_set: |key, value, meta| {
                   let beta = parse_beta(value);
                   #{ actions: [write_beta(beta)], state: #{ ntc_beta: beta, ntc_sensor_type: sensor_type(meta.message.ntc_r25 ?? meta.state.ntc_r25, beta) } }
               },
               convert_get: |key, meta| read_ntc() },
        ],
    })
}

device(#{
    zigbee_model: ["lumi.airrtc.aeu001"],
    model: "UT-A01E",
    vendor: "Aqara",
    description: "Floor heating thermostat W500",
    ota: true,

    extend: [
        lumi::manu_specific_cluster(),
        electricity_meter(#{ current: false, voltage: false, power: #{ divisor: 1 }, energy: #{ divisor: 1000 } }),
        thermostat(#{
            setpoints: #{ values: #{ occupiedHeatingSetpoint: #{ min: 5, max: 40, step: 0.5 } }, configure: #{ skip: true } },
            local_temperature_calibration: #{ values: true },
            temperature_setpoint_hold: #{ configure: #{ skip: true } },
            temperature_setpoint_hold_duration: true,
            system_mode: #{ values: ["off", "heat"] },
            running_state: #{ values: ["idle", "heat", "cool", "fan_only"] },
            setpoints_limit: [["maxHeatSetpointLimit", #{ min: 5, max: 30, step: 0.5 }], ["minHeatSetpointLimit", #{ min: 5, max: 30, step: 0.5 }]],
        }),
        enum_lookup(#{ name: "preset", lookup: [["home", 1], ["away", 2], ["sleep", 3], ["vacation", 5], ["evening", 6], ["manual", 8]], cluster: "manuSpecificLumi", attribute: #{ id: 785, type: 32 }, description: "Preset", access: "ALL", manufacturer_code: 4447 }),
        enum_lookup(#{ name: "state", lookup: [["working", 0], ["idle", 2]], cluster: "manuSpecificLumi", attribute: #{ id: 784, type: 32 }, description: "State", access: "STATE_GET", manufacturer_code: 4447 }),
        humidity(#{ reporting: false }),
        enum_lookup(#{ name: "sensor", lookup: [["internal", 0], ["external", 1], ["ntc", 2]], cluster: "manuSpecificLumi", attribute: #{ id: 640, type: 32 }, description: "Temperature sensor source", access: "ALL", manufacturer_code: 4447 }),
        ntc_sensor(),
        binary(#{ name: "window_detection", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "manuSpecificLumi", attribute: #{ id: 627, type: 32 }, description: "Enables/disables window detection on the device", access: "ALL", manufacturer_code: 4447 }),
        binary(#{ name: "power_outage_memory", cluster: "manuSpecificLumi", attribute: #{ id: 513, type: 16 }, value_on: [true, 1], value_off: [false, 0], description: "Controls the behavior when the device is powered on after power loss", access: "ALL", entity_category: "config", manufacturer_code: 4447 }),
        binary(#{ name: "child_lock", value_on: ["LOCK", 1], value_off: ["UNLOCK", 0], cluster: "manuSpecificLumi", attribute: #{ id: 631, type: 32 }, description: "Enables/disables physical input on the device", access: "ALL", manufacturer_code: 4447 }),
        numeric(#{ name: "hysteresis", value_min: 0, value_max: 3, value_step: 0.5, scale: 10, unit: "°C", cluster: "manuSpecificLumi", attribute: #{ id: 780, type: 32 }, description: "Hysteresis", manufacturer_code: 4447 }),
        identify(),
    ],
});
