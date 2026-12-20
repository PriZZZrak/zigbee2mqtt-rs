// Shared code of the Lytko L101Ze.v2 line — from the Lytko external converter L101Ze_z2m.js
// (https://t.me/LytkoG; firmware 1.5.x..2.0.1, manufacturer code 0x7777 / 30583). Not in
// zigbee-herdsman-converters 26.139.0.
//
// Differs from the external converter:
// - English values, labels, descriptions and error messages; `sensor_type` uses the standard
//   names of the other Lytko scripts ("3.3K", "5.0K", ...).
// - `contact` publishes true when closed and false when open (`e::contact()`), and `recovery`
//   is in the `config` category so Home Assistant area-wide actions don't trigger it.
// - `haElectricalMeasurement` attributes are read by their herdsman names (rmsCurrent,
//   apparentPower, acAlarmsMask) as well as by numeric ID: zigbee-herdsman decodes the standard
//   attributes to names, while the JS source looked them up by ID.

const SENSOR_TYPES = [
    "3.3K", "5.0K", "6.8K", "10.0K", "12.0K",
    "14.8K", "15.0K", "20.0K", "33.0K", "47.0K",
];
const FAULT_CODES = [
    "No fault",
    "Heating while relay off",
    "Overload",
    "Overcurrent",
    "Heater open",
    "Temperature sensor error",
    "Invalid current",
    "Heater degradation",
];
const CONTACT_TYPES = ["Button", "Switch", "Toggle switch"];

fn manuf() { 0x7777 }

fn name_at(names, value) {
    let n = js_number(value);
    if is_integer(n) && n >= 0 && n < names.len() {
        names[n.to_int()]
    } else {
        js_string(value)
    }
}

fn sensor_type_name(value) { name_at(global::SENSOR_TYPES, value) }
fn fault_code_name(value) { name_at(global::FAULT_CODES, value) }
fn contact_type_name(value) { name_at(global::CONTACT_TYPES, value) }

fn action_name(code) {
    switch code {
        1 => "single", 2 => "double", 3 => "hold", 4 => "press", 5 => "release", _ => (),
    }
}

fn on_off_label(value) {
    if js_truthy(value) { "ON" } else { "OFF" }
}

fn first_attr(d, keys) {
    for key in keys {
        if key in d { return d[key]; }
    }
    ()
}

fn joined_csv(values) {
    let parts = [];
    for value in values { parts.push(js_string(value)); }
    join(parts, ",")
}

fn suffixed(payload, msg, meta) {
    let out = #{};
    for key in payload.keys() {
        out[postfix_with_endpoint_name(key, msg, meta)] = payload[key];
    }
    out
}

fn fault_bits() {
    [["fault_heating_while_off", 0x01], ["fault_heater_open", 0x02], ["fault_overcurrent", 0x04],
     ["fault_element_degraded", 0x08], ["fault_sensor", 0x10], ["fault_current_invalid", 0x20],
     ["fault_overload_trip", 0x40]]
}

// ── fromZigbee ────────────────────────────────────────────────────────────────────────────────

fn fz_thermostat_vendor() {
    #{ cluster: "hvacThermostat", types: ["attributeReport", "readResponse"],
       convert: |msg, meta| {
           let d = msg.data;
           let out = #{};
           let sensor = d["65280"];
           if sensor != () { out.sensor_type = sensor_type_name(sensor); }
           let hysteresis = d["65281"];
           if hysteresis != () { out.hysteresis = js_number(hysteresis) / 10.0; }
           let correction = d["65282"];
           if correction != () {
               let n = js_number(correction);
               if n > 127.0 { n -= 256.0; }
               out.correction = n / 10.0;
           }
           let fault = d["65285"];
           if fault != () { out.fault_reason = fault_code_name(fault); }
           suffixed(out, msg, meta)
       } }
}

fn fz_action() {
    #{ cluster: "genMultistateInput", types: ["attributeReport"],
       convert: |msg, meta| {
           let code = msg.data.presentValue;
           let name = action_name(code);
           if name == () { return (); }
           let n = msg.endpoint_name;
           #{ action: if n == () { name } else { `${name}_${n}` } }
       } }
}

fn fz_contact() {
    #{ cluster: "genBinaryInput", types: ["attributeReport", "readResponse"],
       convert: |msg, meta| {
           if msg.data.presentValue == () { return (); }
           let n = msg.endpoint_name;
           let key = if n == () { "contact" } else { `contact_${n}` };
           let out = #{};
           out[key] = js_truthy(msg.data.presentValue);
           out
       } }
}

fn fz_switch_cfg() {
    #{ cluster: "genOnOffSwitchCfg", types: ["attributeReport", "readResponse"],
       convert: |msg, meta| {
           let d = msg.data;
           let out = #{};
           if d.switchType != () { out.switch_type = contact_type_name(d.switchType); }
           let dec = d["65296"];
           if dec != () { out.decoupled = on_off_label(dec); }
           suffixed(out, msg, meta)
       } }
}

fn fz_metering() {
    // `apparentPower` (VA) is exposed as `power` (W), as the source does: fine for the heater,
    // while other loads on the relay models show apparent instead of active power.
    #{ cluster: "haElectricalMeasurement", types: ["attributeReport", "readResponse"],
       convert: |msg, meta| {
           let d = msg.data;
           let out = #{};
           let current = first_attr(d, ["rmsCurrent", "1288"]);
           if current != () { out.current = js_number(current) / 1000.0; }
           let power = first_attr(d, ["apparentPower", "1295"]);
           if power != () { out.power = js_number(power); }
           let mask = first_attr(d, ["acAlarmsMask", "2048"]);
           if mask != () {
               out.fault_mask = mask;
               let bits = js_number(mask).to_int();
               for entry in fault_bits() {
                   out[entry[0]] = if (bits & entry[1]) != 0 { "ON" } else { "OFF" };
               }
           }
           suffixed(out, msg, meta)
       } }
}

fn fz_energy() {
    #{ cluster: "seMetering", types: ["attributeReport", "readResponse"],
       convert: |msg, meta| {
           let v = msg.data.currentSummDelivered;
           if v == () { return #{}; }
           let wh = if type_of(v) == "array" {
               js_number(v[0]) * 4294967296.0 + js_number(v[1])
           } else {
               js_number(v)
           };
           suffixed(#{ energy: wh / 1000.0 }, msg, meta)
       } }
}

// ── toZigbee ──────────────────────────────────────────────────────────────────────────────────

fn tz_sensor_type() {
    #{ key: ["sensor_type"],
       convert_set: |key, value, meta| {
           let names = global::SENSOR_TYPES;
           let text = js_string(value);
           let idx = names.index_of(text);
           if idx < 0 {
               throw `sensor_type: ${text} not one of ${joined_csv(names)}`;
           }
           let state = #{ sensor_type: names[idx] };
           #{ actions: [zcl::write("hvacThermostat", 0xFF00, "enum8", idx, #{ manufacturer_code: manuf() })],
              state: state }
       },
       convert_get: |key, meta| [zcl::read("hvacThermostat", [0xFF00], #{ manufacturer_code: manuf() })] }
}

fn tz_hysteresis() {
    #{ key: ["hysteresis"],
       convert_set: |key, value, meta| {
           let raw = math_round(js_number(value) * 10.0);
           if raw < 5.0 { raw = 5.0; }
           if raw > 50.0 { raw = 50.0; }
           #{ actions: [zcl::write("hvacThermostat", 0xFF01, "uint8", raw, #{ manufacturer_code: manuf() })],
              state: #{ hysteresis: raw / 10.0 } }
       },
       convert_get: |key, meta| [zcl::read("hvacThermostat", [0xFF01], #{ manufacturer_code: manuf() })] }
}

fn tz_correction() {
    #{ key: ["correction"],
       convert_set: |key, value, meta| {
           let raw = math_round(js_number(value) * 10.0);
           if raw > 100.0 { raw = 100.0; }
           if raw < -100.0 { raw = -100.0; }
           #{ actions: [zcl::write("hvacThermostat", 0xFF02, "int8", raw, #{ manufacturer_code: manuf() })],
              state: #{ correction: raw / 10.0 } }
       },
       convert_get: |key, meta| [zcl::read("hvacThermostat", [0xFF02], #{ manufacturer_code: manuf() })] }
}

fn tz_switch_type() {
    #{ key: ["switch_type"],
       convert_set: |key, value, meta| {
           let names = global::CONTACT_TYPES;
           let text = js_string(value);
           let idx = names.index_of(text);
           if idx < 0 {
               throw `switch_type: ${text} not one of ${joined_csv(names)}`;
           }
           let state = #{ switch_type: names[idx] };
           #{ actions: [zcl::write("genOnOffSwitchCfg", "switchType", "enum8", idx)],
              state: state }
       },
       convert_get: |key, meta| [zcl::read("genOnOffSwitchCfg", ["switchType"])] }
}

fn tz_recovery() {
    #{ key: ["recovery"],
       convert_set: |key, value, meta| {
           let on = value == "ON" || value == true || value == 1;
           let actions = if on {
               [zcl::write("hvacUserInterfaceCfg", 0x4901, "enum8", 1,
                   #{ manufacturer_code: manuf(), endpoint: 1 })]
           } else {
               []
           };
           #{ actions: actions, state: #{ recovery: "OFF" } }
       } }
}

fn tz_decoupled() {
    #{ key: ["decoupled"],
       convert_set: |key, value, meta| {
           let text = js_string(value).to_upper();
           let on = text == "ON" || value == true;
           #{ actions: [zcl::write("genOnOffSwitchCfg", 0xFF10, "bool", on,
                  #{ manufacturer_code: manuf() })],
              state: #{ decoupled: if on { "ON" } else { "OFF" } } }
       },
       convert_get: |key, meta| [zcl::read("genOnOffSwitchCfg", [0xFF10], #{ manufacturer_code: manuf() })] }
}

// ── exposes ───────────────────────────────────────────────────────────────────────────────────

fn recovery_expose() {
    e::binary("recovery", access::STATE_SET, "ON", "OFF")
        .with_label("Return to WiFi")
        .with_description("Return to the WiFi firmware: the device reboots into the other partition. A one-shot trigger — the toggle flips back by itself.")
        .with_category("config")
}

fn contact_expose(n) {
    if n == () { e::contact() } else { e::contact().with_endpoint(n) }
}

fn meter_exposes(n) {
    let current = e::current();
    let power = e::power();
    let energy = e::energy();
    if n != () {
        current = current.with_endpoint(n);
        power = power.with_endpoint(n);
        energy = energy.with_endpoint(n);
    }
    [current, power, energy]
}

fn fault_exposes_with(n, detailed) {
    let reason = e::enum_("fault_reason", access::STATE, global::FAULT_CODES).with_label("Fault reason");
    let mask = e::numeric("fault_mask", access::STATE).with_label("Fault mask");
    if detailed {
        reason = reason.with_description("The most important active fault. All of them are in fault_mask.");
        mask = mask.with_description("Bit mask: 0x01 heating while relay off, 0x02 heater open, 0x04 overcurrent, 0x08 degradation, 0x10 sensor, 0x20 invalid current, 0x40 overload.");
    }
    let list = [
        reason,
        mask,
        e::binary("fault_heating_while_off", access::STATE, "ON", "OFF").with_label("Heating while relay off"),
        e::binary("fault_heater_open", access::STATE, "ON", "OFF").with_label("Heater open"),
        e::binary("fault_overcurrent", access::STATE, "ON", "OFF").with_label("Overcurrent"),
        e::binary("fault_element_degraded", access::STATE, "ON", "OFF").with_label("Heater degradation"),
        e::binary("fault_sensor", access::STATE, "ON", "OFF").with_label("Temperature sensor error"),
        e::binary("fault_current_invalid", access::STATE, "ON", "OFF").with_label("Invalid current"),
        e::binary("fault_overload_trip", access::STATE, "ON", "OFF").with_label("Overload protection tripped"),
    ];
    if n != () {
        for i in 0..list.len() { list[i] = list[i].with_endpoint(n); }
    }
    list
}

fn fault_exposes(n) { fault_exposes_with(n, false) }

fn switch_exposes(n) {
    [
        e::switch_().with_endpoint(n),
        e::enum_("switch_type", access::ALL, global::CONTACT_TYPES).with_endpoint(n).with_label("Contact type")
            .with_description("Button: a click toggles the relay. Switch: the position is the state. Toggle switch: each flip changes the state (two-way switch)."),
        e::binary("decoupled", access::ALL, "ON", "OFF").with_endpoint(n).with_label("Decouple from relay")
            .with_description("The wire signal goes to automations and the relay does not react."),
    ]
}

fn thermo_exposes_with(n, detailed) {
    let climate = e::climate()
        .with_setpoint("occupied_heating_setpoint", 5, 40, 0.5)
        .with_local_temperature()
        .with_system_mode(["off", "heat"])
        .with_running_state(["idle", "heat"]);
    let sensor = e::enum_("sensor_type", access::ALL, global::SENSOR_TYPES).with_label("Sensor type")
        .with_description("Floor NTC sensor rating. A wrong type gives a wrong temperature.");
    let hysteresis = e::numeric("hysteresis", access::ALL).with_value_min(0.5).with_value_max(5).with_value_step(0.1)
        .with_unit("°C").with_label("Hysteresis")
        .with_description(if detailed {
            "How far the temperature must deviate before the relay switches. Less is more precise, but the relay clicks more often."
        } else {
            "How far the temperature must deviate before the relay switches."
        });
    let correction = e::numeric("correction", access::ALL).with_value_min(-10).with_value_max(10).with_value_step(0.1)
        .with_unit("°C").with_label("Correction")
        .with_description(if detailed {
            "Sensor reading offset. If the device shows 2 °C above the real floor temperature, set -2."
        } else {
            "Sensor reading offset."
        });
    if n != () {
        climate = climate.with_endpoint(n);
        sensor = sensor.with_endpoint(n);
        hysteresis = hysteresis.with_endpoint(n);
        correction = correction.with_endpoint(n);
    }
    [climate, sensor, hysteresis, correction]
}

fn thermo_exposes(n) { thermo_exposes_with(n, false) }

fn single_exposes() {
    thermo_exposes_with((), true)
        + meter_exposes(())
        + fault_exposes_with((), true)
        + [
            e::action(["single", "double", "hold", "press", "release"])
                .with_description("Virtual input — a separate button on two wires (EP3)"),
            contact_expose(()),
            recovery_expose(),
        ]
}

// ── converter lists ───────────────────────────────────────────────────────────────────────────

fn fz_single() {
    [
        fz::thermostat(),
        fz_thermostat_vendor(),
        fz_metering(),
        fz_energy(),
        fz_action(),
        fz_contact(),
    ]
}

fn tz_single() {
    [
        tz::thermostat_occupied_heating_setpoint(),
        tz::thermostat_system_mode(),
        tz::thermostat_local_temperature(),
        tz::thermostat_running_state(),
        tz_sensor_type(),
        tz_hysteresis(),
        tz_correction(),
        tz_recovery(),
    ]
}

fn fz_multi() {
    [
        fz::thermostat(),
        fz::on_off(),
        fz_thermostat_vendor(),
        fz_switch_cfg(),
        fz_metering(),
        fz_energy(),
        fz_action(),
        fz_contact(),
    ]
}

fn tz_multi() {
    [
        tz::thermostat_occupied_heating_setpoint(),
        tz::thermostat_system_mode(),
        tz::thermostat_local_temperature(),
        tz::thermostat_running_state(),
        tz::on_off(),
        tz_recovery(),
        tz_sensor_type(),
        tz_hysteresis(),
        tz_correction(),
        tz_switch_type(),
        tz_decoupled(),
    ]
}

// ── configure ─────────────────────────────────────────────────────────────────────────────────

fn bind_opt(cluster, ep) { zcl::optional(zcl::bind(cluster, #{ endpoint: ep })) }

fn configure_t(ep) {
    [
        bind_opt("hvacThermostat", ep),
        bind_opt("haElectricalMeasurement", ep),
        bind_opt("seMetering", ep),
        zcl::optional(zcl::read("hvacThermostat",
            ["localTemp", "occupiedHeatingSetpoint", "systemMode", "runningState"], #{ endpoint: ep })),
        zcl::optional(zcl::read("hvacThermostat",
            [0xFF00, 0xFF01, 0xFF02, 0xFF05], #{ endpoint: ep, manufacturer_code: manuf() })),
        zcl::optional(zcl::read("haElectricalMeasurement", [0x0508, 0x050F, 0x0800], #{ endpoint: ep })),
        zcl::optional(zcl::read("seMetering", ["currentSummDelivered"], #{ endpoint: ep })),
    ]
}

fn configure_s(ep) {
    [
        bind_opt("genOnOff", ep),
        bind_opt("genBinaryInput", ep),
        bind_opt("haElectricalMeasurement", ep),
        bind_opt("seMetering", ep),
        zcl::optional(zcl::read("genOnOff", ["onOff", "startUpOnOff"], #{ endpoint: ep })),
        zcl::optional(zcl::read("genOnOffSwitchCfg", ["switchType"], #{ endpoint: ep })),
        zcl::optional(zcl::read("genOnOffSwitchCfg", [0xFF10], #{ endpoint: ep, manufacturer_code: manuf() })),
        zcl::optional(zcl::read("genBinaryInput", ["presentValue"], #{ endpoint: ep })),
        zcl::optional(zcl::read("haElectricalMeasurement", [0x0508, 0x050F, 0x0800], #{ endpoint: ep })),
        zcl::optional(zcl::read("seMetering", ["currentSummDelivered"], #{ endpoint: ep })),
    ]
}

fn configure_button() {
    [
        bind_opt("genBinaryInput", 3),
        zcl::optional(zcl::read("genBinaryInput", ["presentValue"], #{ endpoint: 3 })),
    ]
}

fn single_configure() {
    configure_t(1) + [zcl::if_device(#{ endpoint: [3] }, configure_button())]
}

fn single_switch_configure() {
    configure_s(1) + [zcl::if_device(#{ endpoint: [3] }, configure_button())]
}

fn configure_tt() {
    [zcl::if_device(#{ endpoint: [1] }, configure_t(1)), zcl::if_device(#{ endpoint: [2] }, configure_t(2))]
}

fn configure_ts() {
    [zcl::if_device(#{ endpoint: [1] }, configure_t(1)), zcl::if_device(#{ endpoint: [2] }, configure_s(2))]
}

fn configure_ss() {
    [zcl::if_device(#{ endpoint: [1] }, configure_s(1)), zcl::if_device(#{ endpoint: [2] }, configure_s(2))]
}
