// Converters of herdsman's src/devices/eurotronic.ts (`fzLocal` / `tzLocal`), shared by its
// radiator thermostats. The manufacturer specific hostFlags (16392) hold the mirrored display
// (0x02), the mode (0x04 heat, 0x10 auto, 0x20 off) and the child lock (0x80).

const EUROTRONIC = #{ manufacturer_code: 0x1037 };

// fzLocal.eurotronic_thermostat; `dont_map_pi_heating_demand`: meta.thermostat's
fn fz_thermostat(dont_map_pi_heating_demand) {
    #{ cluster: "hvacThermostat", types: ["attributeReport", "readResponse"],
       convert: |msg, meta| {
           let result = fz::thermostat(#{ dont_map_pi_heating_demand: dont_map_pi_heating_demand }).convert(msg, meta);
           if result == () { result = #{}; }
           let data = msg.data;
           if is_number(data.currentHeatingSetpoint) {
               result.current_heating_setpoint = precision_round(data.currentHeatingSetpoint, 2) / 100.0;
           }
           if is_number(data.hostFlags) {
               let flags = data.hostFlags;
               result.child_lock = if (flags & 0x80) != 0 { "LOCK" } else { "UNLOCK" };
               result.mirror_display = if (flags & 0x02) != 0 { "ON" } else { "OFF" };
               // off is written as 0x20 and auto as 0x10, but off is reported as 0x10 (as 0x20 by
               // the Comet valve) and auto as neither
               result.system_mode = if (flags & 0x30) != 0 { "off" } else if (flags & 0x04) != 0 { "heat" } else { "auto" };
           }
           if is_number(data.errorStatus) { result.error_status = data.errorStatus; }
           if is_number(data.trvMode) { result.trv_mode = data.trvMode; }
           if is_number(data.valvePosition) { result.valve_position = data.valvePosition; }
           if data.pIHeatingDemand != () { result.running_state = if data.pIHeatingDemand >= 10 { "heat" } else { "idle" }; }
           result
       } }
}

// The flags of the state with the property being set replaced
fn host_flags(mirror_display, system_mode, child_lock) {
    let flags = 0x01; // bit 0 is always 1
    if mirror_display == "ON" { flags |= 0x02; }
    flags |= switch system_mode { "off" => 0x20, "heat" => 0x04, _ => 0x10 };
    if child_lock == "LOCK" { flags |= 0x80; }
    flags
}

fn write_host_flags(key, value, flags) {
    let state = #{};
    state[key] = value;
    #{ actions: [read_attribute("hostFlags"), zcl::write("hvacThermostat", 16392, "uint24", flags, global::EUROTRONIC)], state: state }
}

fn read_attribute(attribute) { zcl::read("hvacThermostat", [attribute], global::EUROTRONIC) }

fn tz_host_flags() {
    #{ key: ["eurotronic_host_flags", "system_mode"],
       convert_set: |key, value, meta| write_host_flags(key, value, host_flags(meta.state.mirror_display, value, meta.state.child_lock)),
       convert_get: |key, meta| [read_attribute("hostFlags")] }
}

fn tz_child_lock() {
    #{ key: ["eurotronic_child_lock", "child_lock"],
       convert_set: |key, value, meta| write_host_flags(key, value, host_flags(meta.state.mirror_display, meta.state.system_mode, value)) }
}

fn tz_mirror_display() {
    #{ key: ["eurotronic_mirror_display", "mirror_display"],
       convert_set: |key, value, meta| write_host_flags(key, value, host_flags(value, meta.state.system_mode, meta.state.child_lock)),
       convert_get: |key, meta| [read_attribute("hostFlags")] }
}

fn tz_error_status() {
    #{ key: ["eurotronic_error_status"], convert_get: |key, meta| [read_attribute("errorStatus")] }
}

// The valve reports the setpoint it took, so no state
fn tz_current_heating_setpoint() {
    #{ key: ["current_heating_setpoint"],
       convert_set: |key, value, meta| {
           assert_number(value, key);
           let halves = math_round(js_number(to_fixed(value * 2.0, 1))) / 2.0;
           #{ actions: [zcl::write("hvacThermostat", 16387, "int16", js_number(to_fixed(halves, 1)) * 100.0, global::EUROTRONIC)] }
       },
       convert_get: |key, meta| [read_attribute("currentHeatingSetpoint")] }
}

fn tz_attribute(keys, id, data_type, attribute) {
    #{ key: keys,
       convert_set: |key, value, meta| {
           let state = #{};
           state[key] = value;
           #{ actions: [zcl::write("hvacThermostat", id, data_type, value, global::EUROTRONIC)], state: state }
       },
       convert_get: |key, meta| [read_attribute(attribute)] }
}

fn tz_trv_mode() { tz_attribute(["eurotronic_trv_mode", "trv_mode"], 16384, "enum8", "trvMode") }

fn tz_valve_position() { tz_attribute(["eurotronic_valve_position", "valve_position"], 16385, "uint8", "valvePosition") }
