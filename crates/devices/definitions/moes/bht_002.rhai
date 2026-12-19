// Moes BHT-002 — Moes BHT series Thermostat
// Port of the zigbee-herdsman-converters definition (src/devices/moes.ts, "BHT-002").
// legacy.fz.moes_thermostat and the legacy.tz.moes_thermostat_* converters in Rhai: the first
// datapoint of a message. _TZE200_5toc8efa / _TZE204_5toc8efa report and take temperatures in
// tenths.

const PROGRAM_DAYS = ["weekdays", "saturday", "sunday"];

fn tenths(meta) { ["_TZE200_5toc8efa", "_TZE204_5toc8efa"].contains(meta.device.manufacturer_name) }

// `value / 10` on the devices in tenths, else the value
fn scaled_from(meta, value) { if tenths(meta) { value / 10.0 } else { value } }

// `sendDataPointValue(entity, dp, value * 10)` on the devices in tenths, else the value
fn send_scaled(meta, dp, value) { tuya::send_dp(dp, tuya::DP_VALUE, if tenths(meta) { value * 10 } else { value }, #{ legacy: true }) }

// datapoint 101: hour, minute and setpoint (in half degrees) of 4 periods of 3 days; past the end
// of the data an hour or minute is undefined (left out), a setpoint NaN (null)
fn program_from(value) {
    let program = #{};
    let i = 0;
    for day in global::PROGRAM_DAYS {
        for p in 1..=4 {
            let prefix = `${day}_p${p}_`;
            if i < value.len() { program[prefix + "hour"] = value[i]; }
            if i + 1 < value.len() { program[prefix + "minute"] = value[i + 1]; }
            program[prefix + "temperature"] = if i + 2 < value.len() { value[i + 2] / 2.0 } else { () };
            i += 3;
        }
    }
    program
}

// `Buffer.from([Math.floor(hour), Math.floor(minute), Math.round(temperature * 2), ..])`
fn program_to(program) {
    let bytes = [];
    for day in global::PROGRAM_DAYS {
        for p in 1..=4 {
            let prefix = `${day}_p${p}_`;
            bytes += [js_number(program[prefix + "hour"]).floor(), js_number(program[prefix + "minute"]).floor(), math_round(js_number(program[prefix + "temperature"]) * 2)];
        }
    }
    buffer::from(bytes)
}

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_aoclfnxz" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_ztvwu4nk" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_5toc8efa" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_5toc8efa" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_ye5jkfsb" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_ye5jkfsb" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_aoclfnxz" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_u9bfwha0" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_u9bfwha0" },
    ],
    model: "BHT-002",
    vendor: "Moes",
    description: "Moes BHT series Thermostat",
    white_label: [
        #{ vendor: "Moes", model: "BHT-002/BHT-006", description: "Smart heating thermostat", fingerprint: [#{ manufacturer_name: "_TZE204_aoclfnxz" }] },
    ],

    exposes: |device, options| {
        let exposes = [
            e::child_lock(),
            e::numeric("deadzone_temperature", access::STATE_SET).with_unit("°C").with_description("The delta between local_temperature and current_heating_setpoint to trigger Heat").with_value_min(0).with_value_max(5).with_value_step(1),
            e::numeric("max_temperature_limit", access::STATE_SET).with_unit("°C").with_description("Maximum temperature limit. Cuts the thermostat out regardless of air temperature if the external floor sensor exceeds this temperature. Only used by the thermostat when in AL sensor mode.").with_value_min(0).with_value_max(80),
            e::numeric("min_temperature_limit", access::STATE_SET).with_unit("°C").with_description("Minimum temperature limit for frost protection. Turns the thermostat on regardless of setpoint if the temperature drops below this.").with_value_min(1).with_value_max(10),
        ];
        if device.manufacturer_name == "_TZE200_aoclfnxz" {
            exposes += [
                e::climate().with_setpoint("current_heating_setpoint", 5, 90, 1, access::STATE_SET).with_local_temperature(access::STATE, "Current temperature measured on the device").with_local_temperature_calibration(-30, 30, 0.1, access::STATE_SET).with_system_mode(["off", "heat"], access::STATE_SET, "Mode of this device").with_running_state(["idle", "heat"], access::STATE, "The current running state").with_preset(["hold", "program"], "Mode of this device (similar to system_mode)"),
            ];
        } else if device.manufacturer_name == "_TZE204_5toc8efa" {
            exposes += [
                e::climate().with_setpoint("current_heating_setpoint", 5, 90, 0.5, access::STATE_SET).with_local_temperature(access::STATE, "Current temperature measured on the device").with_local_temperature_calibration(-30, 30, 0.1, access::STATE_SET).with_system_mode(["off", "heat"], access::STATE_SET, "Mode of this device").with_running_state(["idle", "heat", "cool"], access::STATE, "The current running state").with_preset(["hold", "program"], "Mode of this device (similar to system_mode)"),
            ];
        } else if device.manufacturer_name == "_TZE204_aoclfnxz" {
            exposes += [
                e::climate().with_setpoint("current_heating_setpoint", 5, 90, 1, access::STATE_SET).with_local_temperature(access::STATE, "Current temperature measured on the device").with_local_temperature_calibration(-30, 30, 1, access::STATE_SET).with_system_mode(["off", "heat"], access::STATE_SET, "Mode of this device").with_running_state(["idle", "heat", "cool"], access::STATE, "The current running state").with_preset(["hold", "program"], "Mode of this device (similar to system_mode)"),
            ];
        } else {
            exposes += [
                e::climate().with_setpoint("current_heating_setpoint", 5, 90, 1, access::STATE_SET).with_local_temperature(access::STATE, "Current temperature measured on the device").with_local_temperature_calibration(-30, 30, 0.1, access::STATE_SET).with_system_mode(["off", "heat"], access::STATE_SET, "Mode of this device").with_running_state(["idle", "heat", "cool"], access::STATE, "The current running state").with_preset(["hold", "program"], "Mode of this device (similar to system_mode)"),
            ];
        }
        exposes += [
            e::enum_("sensor", access::STATE_SET, ["IN", "AL", "OU"]).with_description("Select temperature sensor to use").with_category("config"),
            e::composite("program", "program", access::STATE_SET).with_description("Time of day and setpoint to use when in program mode").with_feature(e::numeric("weekdays_p1_hour", access::STATE_SET).with_unit("h").with_value_min(0).with_value_max(23)).with_feature(e::numeric("weekdays_p1_minute", access::STATE_SET).with_unit("m").with_value_min(0).with_value_max(59)).with_feature(e::numeric("weekdays_p1_temperature", access::STATE_SET).with_unit("°C").with_value_min(5).with_value_max(35).with_value_step(0.5)).with_feature(e::numeric("weekdays_p2_hour", access::STATE_SET).with_unit("h").with_value_min(0).with_value_max(23)).with_feature(e::numeric("weekdays_p2_minute", access::STATE_SET).with_unit("m").with_value_min(0).with_value_max(59)).with_feature(e::numeric("weekdays_p2_temperature", access::STATE_SET).with_unit("°C").with_value_min(5).with_value_max(35).with_value_step(0.5)).with_feature(e::numeric("weekdays_p3_hour", access::STATE_SET).with_unit("h").with_value_min(0).with_value_max(23)).with_feature(e::numeric("weekdays_p3_minute", access::STATE_SET).with_unit("m").with_value_min(0).with_value_max(59)).with_feature(e::numeric("weekdays_p3_temperature", access::STATE_SET).with_unit("°C").with_value_min(5).with_value_max(35).with_value_step(0.5)).with_feature(e::numeric("weekdays_p4_hour", access::STATE_SET).with_unit("h").with_value_min(0).with_value_max(23)).with_feature(e::numeric("weekdays_p4_minute", access::STATE_SET).with_unit("m").with_value_min(0).with_value_max(59)).with_feature(e::numeric("weekdays_p4_temperature", access::STATE_SET).with_unit("°C").with_value_min(5).with_value_max(35).with_value_step(0.5)).with_feature(e::numeric("saturday_p1_hour", access::STATE_SET).with_unit("h").with_value_min(0).with_value_max(23)).with_feature(e::numeric("saturday_p1_minute", access::STATE_SET).with_unit("m").with_value_min(0).with_value_max(59)).with_feature(e::numeric("saturday_p1_temperature", access::STATE_SET).with_unit("°C").with_value_min(5).with_value_max(35).with_value_step(0.5)).with_feature(e::numeric("saturday_p2_hour", access::STATE_SET).with_unit("h").with_value_min(0).with_value_max(23)).with_feature(e::numeric("saturday_p2_minute", access::STATE_SET).with_unit("m").with_value_min(0).with_value_max(59)).with_feature(e::numeric("saturday_p2_temperature", access::STATE_SET).with_unit("°C").with_value_min(5).with_value_max(35).with_value_step(0.5)).with_feature(e::numeric("saturday_p3_hour", access::STATE_SET).with_unit("h").with_value_min(0).with_value_max(23)).with_feature(e::numeric("saturday_p3_minute", access::STATE_SET).with_unit("m").with_value_min(0).with_value_max(59)).with_feature(e::numeric("saturday_p3_temperature", access::STATE_SET).with_unit("°C").with_value_min(5).with_value_max(35).with_value_step(0.5)).with_feature(e::numeric("saturday_p4_hour", access::STATE_SET).with_unit("h").with_value_min(0).with_value_max(23)).with_feature(e::numeric("saturday_p4_minute", access::STATE_SET).with_unit("m").with_value_min(0).with_value_max(59)).with_feature(e::numeric("saturday_p4_temperature", access::STATE_SET).with_unit("°C").with_value_min(5).with_value_max(35).with_value_step(0.5)).with_feature(e::numeric("sunday_p1_hour", access::STATE_SET).with_unit("h").with_value_min(0).with_value_max(23)).with_feature(e::numeric("sunday_p1_minute", access::STATE_SET).with_unit("m").with_value_min(0).with_value_max(59)).with_feature(e::numeric("sunday_p1_temperature", access::STATE_SET).with_unit("°C").with_value_min(5).with_value_max(35).with_value_step(0.5)).with_feature(e::numeric("sunday_p2_hour", access::STATE_SET).with_unit("h").with_value_min(0).with_value_max(23)).with_feature(e::numeric("sunday_p2_minute", access::STATE_SET).with_unit("m").with_value_min(0).with_value_max(59)).with_feature(e::numeric("sunday_p2_temperature", access::STATE_SET).with_unit("°C").with_value_min(5).with_value_max(35).with_value_step(0.5)).with_feature(e::numeric("sunday_p3_hour", access::STATE_SET).with_unit("h").with_value_min(0).with_value_max(23)).with_feature(e::numeric("sunday_p3_minute", access::STATE_SET).with_unit("m").with_value_min(0).with_value_max(59)).with_feature(e::numeric("sunday_p3_temperature", access::STATE_SET).with_unit("°C").with_value_min(5).with_value_max(35).with_value_step(0.5)).with_feature(e::numeric("sunday_p4_hour", access::STATE_SET).with_unit("h").with_value_min(0).with_value_max(23)).with_feature(e::numeric("sunday_p4_minute", access::STATE_SET).with_unit("m").with_value_min(0).with_value_max(59)).with_feature(e::numeric("sunday_p4_temperature", access::STATE_SET).with_unit("°C").with_value_min(5).with_value_max(35).with_value_step(0.5)),
        ];
        exposes
    },

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataResponse", "commandDataReport"],
           convert: |msg, meta| {
               let dp_value = msg.data.dpValues[0];
               let value = tuya::dp_value(dp_value);
               // the firmware occasionally sends datapoint 16 with an invalid datatype, which would
               // publish an undefined setpoint
               if value == () { return (); }
               switch dp_value.dp {
                   101 => #{ program: program_from(value) },
                   // on standby: OFF, running: ON
                   1 => #{ system_mode: if js_truthy(value) { "heat" } else { "off" } },
                   2 => { let preset = if js_truthy(value) { "program" } else { "hold" }; #{ preset_mode: preset, preset: preset } }
                   40 => #{ child_lock: if js_truthy(value) { "LOCK" } else { "UNLOCK" } },
                   16 => #{ current_heating_setpoint: scaled_from(meta, value) },
                   26 => #{ min_temperature_limit: scaled_from(meta, value) },
                   18 => #{ max_temperature_limit: scaled_from(meta, value) },
                   19 => #{ max_temperature: scaled_from(meta, value) },
                   20 => #{ deadzone_temperature: scaled_from(meta, value) },
                   24 => {
                       let temperature = if tenths(meta) { value / 10.0 } else {
                           let t = if (value & (1 << 15)) != 0 { value - (1 << 16) + 1 } else { value };
                           // https://github.com/Koenkk/zigbee2mqtt/issues/11980
                           if ["_TZE200_ztvwu4nk", "_TZE200_ye5jkfsb", "_TZE284_ye5jkfsb"].contains(meta.device.manufacturer_name) { t } else { t / 10.0 }
                       };
                       let temperature = js_parse_float(to_fixed(temperature, 1));
                       if temperature < 100 { #{ local_temperature: temperature } }
                   }
                   // negative values as a complement
                   27 => #{ local_temperature_calibration: if value > 4000 { value - 4096 } else { value } },
                   // inverted; preset_mode is deprecated
                   3 => { let preset = if js_truthy(value) { "hold" } else { "program" }; #{ preset_mode: preset, preset: preset } }
                   36 => #{ heat: if js_truthy(value) { "OFF" } else { "ON" }, running_state: if js_truthy(value) { "idle" } else { "heat" } },
                   43 => #{ sensor: switch value { 0 => "IN", 1 => "AL", 2 => "OU", _ => "not_supported" } },
                   28 => switch value { 0 => #{ fan_mode: "low" }, 1 => #{ fan_mode: "medium" }, 2 => #{ fan_mode: "high" }, 3 => #{ fan_mode: "auto" }, _ => #{} },
               }
           } },
    ],
    to_zigbee: [
        #{ key: ["child_lock"], convert_set: |key, value, meta| tuya::send_dp(40, tuya::DP_BOOL, value == "LOCK") },
        #{ key: ["current_heating_setpoint"], convert_set: |key, value, meta| send_scaled(meta, 16, value) },
        #{ key: ["preset"],
           convert_set: |key, value, meta| [
               tuya::send_dp(2, tuya::DP_ENUM, if value == "hold" { 0 } else { 1 }),
               tuya::send_dp(3, tuya::DP_ENUM, if value == "program" { 0 } else { 1 }),
           ] },
        #{ key: ["system_mode"], convert_set: |key, value, meta| tuya::send_dp(1, tuya::DP_BOOL, value == "heat") },
        #{ key: ["sensor"],
           convert_set: |key, value, meta| {
               let sensor = value;
               if type_of(value) == "string" {
                   sensor = switch value.to_lower() {
                       "in" => 0, "al" => 1, "ou" => 2,
                       _ => throw `'${value.to_lower()}' not allowed, choose between: in,al,ou`,
                   };
               }
               if type_of(sensor) != "i64" || sensor < 0 || sensor > 2 { throw `Unsupported value: ${value}`; }
               tuya::send_dp(43, tuya::DP_ENUM, sensor)
           } },
        #{ key: ["local_temperature_calibration"],
           convert_set: |key, value, meta| tuya::send_dp(27, tuya::DP_VALUE, if value < 0 { 4096 + value } else { value }, #{ legacy: true }) },
        #{ key: ["deadzone_temperature"], convert_set: |key, value, meta| send_scaled(meta, 20, value) },
        #{ key: ["max_temperature_limit"], convert_set: |key, value, meta| send_scaled(meta, 18, value) },
        #{ key: ["min_temperature_limit"], convert_set: |key, value, meta| send_scaled(meta, 26, value) },
        #{ key: ["program"],
           convert_set: |key, value, meta| {
               if !js_truthy(meta.state.program) {
                   log_warning("Existing program state not set.");
                   return [];
               }
               // the changed values merged into the program, all sent in one go
               let program = meta.state.program;
               program.mixin(value);
               tuya::send_dp(101, tuya::DP_RAW, program_to(program))
           } },
    ],

    extend: [
        tuya::base(#{ force_time_updates: true, time_start: "1970" }),
    ],
});
