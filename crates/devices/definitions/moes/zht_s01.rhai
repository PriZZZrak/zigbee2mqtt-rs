// Moes ZHT-S01 — Zigbee wall thermostat (air/internal temperature priority)
// Port of the zigbee-herdsman-converters definition (src/devices/moes.ts, "ZHT-S01").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_rlytpmij" },
    ],
    model: "ZHT-S01",
    vendor: "Moes",
    description: "Zigbee wall thermostat (air/internal temperature priority)",

    exposes: [
        e::child_lock(),
        e::enum_("system_mode", access::STATE_SET, ["off", "heat"]).with_description("Thermostat system mode (device enabled/disabled)"),
        e::climate().with_preset(["manual", "auto", "eco"], "Mode of this device (similar to system_mode)").with_running_state(["idle", "heat"], access::STATE, "The current running state").with_system_mode(["off", "heat"], access::STATE, "Mode of this device").with_setpoint("current_heating_setpoint", 5, 35, 0.5, access::STATE_SET).with_local_temperature(access::STATE, "Current temperature measured on the device").with_local_temperature_calibration(-9, 9, 1, access::STATE_SET),
        e::numeric("floor_temperature", access::STATE).with_unit("°C").with_description("Temperature from floor sensor (secondary)"),
        e::binary("valve_state", access::STATE, "OPEN", "CLOSED").with_description("Valve state"),
        e::enum_("fault_alarm", access::STATE, ["none", "e1", "e2", "e3", "e1_e2", "e1_e3", "e2_e3", "e1_e2_e3"]).with_description("Fault alarm status"),
        e::enum_("sensor", access::STATE_SET, ["internal", "external", "both"]).with_description("Temperature sensor selection"),
        e::enum_("temperature_scale", access::STATE_SET, ["celsius", "fahrenheit"]).with_description("Temperature scale (WARNING: converter only supports Celsius datapoints)"),
        e::enum_("backlight_brightness", access::STATE_SET, ["off", "low", "medium", "high"]).with_description("Backlight brightness"),
        e::binary("antifreeze", access::STATE_SET, "ON", "OFF").with_description("Antifreeze mode"),
        e::numeric("min_temperature_limit", access::STATE_SET).with_unit("°C").with_description("Minimum temperature limit").with_value_min(5).with_value_max(20).with_value_step(1),
        e::numeric("max_temperature_limit", access::STATE_SET).with_unit("°C").with_description("Maximum temperature limit").with_value_min(30).with_value_max(70).with_value_step(1),
        e::numeric("deadzone_temperature", access::STATE_SET).with_unit("°C").with_description("Temperature hysteresis/deadzone").with_value_min(0.5).with_value_max(3).with_value_step(0.5),
        e::numeric("eco_temperature", access::STATE_SET).with_unit("°C").with_description("ECO mode temperature setting").with_value_min(5).with_value_max(35).with_value_step(1),
        e::enum_("program_mode", access::STATE_SET, ["off", "weekend", "single_break", "no_day_off"]).with_description("Weekly programming mode type"),
        e::binary("factory_reset", access::SET, "ON", "OFF").with_description("Factory reset (use with caution)"),
        e::numeric("weekday_1_hour", access::STATE_SET).with_description("Weekday P1 get_up_in_the_morning - Hour").with_value_min(0).with_value_max(23).with_value_step(1).with_preset("default", 6, "Default value"),
        e::numeric("weekday_1_minute", access::STATE_SET).with_description("Weekday P1 get_up_in_the_morning - Minute").with_value_min(0).with_value_max(59).with_value_step(1).with_preset("default", 0, "Default value"),
        e::numeric("weekday_1_temp", access::STATE_SET).with_unit("°C").with_description("Weekday P1 get_up_in_the_morning - Temperature").with_value_min(5).with_value_max(35).with_value_step(0.5).with_preset("default", 20, "Default value"),
        e::numeric("weekday_2_hour", access::STATE_SET).with_description("Weekday P2 go_out_in_the_morning - Hour").with_value_min(0).with_value_max(23).with_value_step(1).with_preset("default", 8, "Default value"),
        e::numeric("weekday_2_minute", access::STATE_SET).with_description("Weekday P2 go_out_in_the_morning - Minute").with_value_min(0).with_value_max(59).with_value_step(1).with_preset("default", 0, "Default value"),
        e::numeric("weekday_2_temp", access::STATE_SET).with_unit("°C").with_description("Weekday P2 go_out_in_the_morning - Temperature").with_value_min(5).with_value_max(35).with_value_step(0.5).with_preset("default", 16, "Default value"),
        e::numeric("weekday_3_hour", access::STATE_SET).with_description("Weekday P3 back_home_in_the_noon - Hour").with_value_min(0).with_value_max(23).with_value_step(1).with_preset("default", 11, "Default value"),
        e::numeric("weekday_3_minute", access::STATE_SET).with_description("Weekday P3 back_home_in_the_noon - Minute").with_value_min(0).with_value_max(59).with_value_step(1).with_preset("default", 30, "Default value"),
        e::numeric("weekday_3_temp", access::STATE_SET).with_unit("°C").with_description("Weekday P3 back_home_in_the_noon - Temperature").with_value_min(5).with_value_max(35).with_value_step(0.5).with_preset("default", 20, "Default value"),
        e::numeric("weekday_4_hour", access::STATE_SET).with_description("Weekday P4 go_out_in_the_noon - Hour").with_value_min(0).with_value_max(23).with_value_step(1).with_preset("default", 12, "Default value"),
        e::numeric("weekday_4_minute", access::STATE_SET).with_description("Weekday P4 go_out_in_the_noon - Minute").with_value_min(0).with_value_max(59).with_value_step(1).with_preset("default", 30, "Default value"),
        e::numeric("weekday_4_temp", access::STATE_SET).with_unit("°C").with_description("Weekday P4 go_out_in_the_noon - Temperature").with_value_min(5).with_value_max(35).with_value_step(0.5).with_preset("default", 16, "Default value"),
        e::numeric("weekday_5_hour", access::STATE_SET).with_description("Weekday P5 back_home_in_the_evening - Hour").with_value_min(0).with_value_max(23).with_value_step(1).with_preset("default", 17, "Default value"),
        e::numeric("weekday_5_minute", access::STATE_SET).with_description("Weekday P5 back_home_in_the_evening - Minute").with_value_min(0).with_value_max(59).with_value_step(1).with_preset("default", 0, "Default value"),
        e::numeric("weekday_5_temp", access::STATE_SET).with_unit("°C").with_description("Weekday P5 back_home_in_the_evening - Temperature").with_value_min(5).with_value_max(35).with_value_step(0.5).with_preset("default", 20, "Default value"),
        e::numeric("weekday_6_hour", access::STATE_SET).with_description("Weekday P6 sleep_at_night - Hour").with_value_min(0).with_value_max(23).with_value_step(1).with_preset("default", 22, "Default value"),
        e::numeric("weekday_6_minute", access::STATE_SET).with_description("Weekday P6 sleep_at_night - Minute").with_value_min(0).with_value_max(59).with_value_step(1).with_preset("default", 0, "Default value"),
        e::numeric("weekday_6_temp", access::STATE_SET).with_unit("°C").with_description("Weekday P6 sleep_at_night - Temperature").with_value_min(5).with_value_max(35).with_value_step(0.5).with_preset("default", 16, "Default value"),
        e::numeric("weekend_1_hour", access::STATE_SET).with_description("Weekend P1 get_up - Hour").with_value_min(0).with_value_max(23).with_value_step(1).with_preset("default", 8, "Default value"),
        e::numeric("weekend_1_minute", access::STATE_SET).with_description("Weekend P1 get_up - Minute").with_value_min(0).with_value_max(59).with_value_step(1).with_preset("default", 0, "Default value"),
        e::numeric("weekend_1_temp", access::STATE_SET).with_unit("°C").with_description("Weekend P1 get_up - Temperature").with_value_min(5).with_value_max(35).with_value_step(0.5).with_preset("default", 20, "Default value"),
        e::numeric("weekend_2_hour", access::STATE_SET).with_description("Weekend P2 sleep - Hour").with_value_min(0).with_value_max(23).with_value_step(1).with_preset("default", 23, "Default value"),
        e::numeric("weekend_2_minute", access::STATE_SET).with_description("Weekend P2 sleep - Minute").with_value_min(0).with_value_max(59).with_value_step(1).with_preset("default", 0, "Default value"),
        e::numeric("weekend_2_temp", access::STATE_SET).with_unit("°C").with_description("Weekend P2 sleep - Temperature").with_value_min(5).with_value_max(35).with_value_step(0.5).with_preset("default", 16, "Default value"),
    ],

    extend: [
        tuya::base(#{ force_time_updates: true, time_start: "1970" }),
        tuya::datapoints([
            [1, "system_mode", #{ from: |v, meta| if v == true { "heat" } else { "off" }, to: |v, meta| v == "heat" }],
            [2, "preset", #{ lookup: #{ "auto": tuya::enum_(0), "manual": tuya::enum_(1), "eco": tuya::enum_(2) } }],
            [3, "backlight_brightness", #{ lookup: #{ "off": tuya::enum_(0), "low": tuya::enum_(1), "medium": tuya::enum_(2), "high": tuya::enum_(3) } }],
            [19, "local_temperature_calibration", "raw"],
            [20, "fault_alarm", #{ from: |v, meta| {
                let faults = [];
                if (v & 1) != 0 { faults.push("e1"); }
                if (v & 2) != 0 { faults.push("e2"); }
                if (v & 4) != 0 { faults.push("e3"); }
                if faults.is_empty() { "none" } else { faults.reduce(|text, fault, i| if i == 0 { fault } else { text + "_" + fault }, "") }
            } }],
            [28, "factory_reset", "onOff"],
            [32, "sensor", #{ lookup: #{ "internal": tuya::enum_(0), "external": tuya::enum_(1), "both": tuya::enum_(2) } }],
            [39, "child_lock", "lockUnlock"],
            [46, "temperature_scale", #{ lookup: #{ "celsius": tuya::enum_(0), "fahrenheit": tuya::enum_(1) } }],
            [47, "running_state", #{ lookup: #{ "heat": tuya::enum_(0), "idle": tuya::enum_(1) } }],
            [47, "valve_state", #{ lookup: #{ "OPEN": tuya::enum_(0), "CLOSED": tuya::enum_(1) } }],
            [117, "local_temperature", "divideBy10"],
            [101, "floor_temperature", "divideBy10"],
            [103, "antifreeze", #{ from: |v, meta| if v == true { "ON" } else { "OFF" }, to: |v, meta| v == "ON" }],
            [104, "program_mode", #{ lookup: #{ "off": tuya::enum_(0), "weekend": tuya::enum_(1), "single_break": tuya::enum_(2), "no_day_off": tuya::enum_(3) } }],
            [106, "deadzone_temperature", "divideBy10"],
            [107, "eco_temperature", "raw"],
            [111, "current_heating_setpoint", "divideBy10"],
            [114, "max_temperature_limit", "divideBy10"],
            [116, "min_temperature_limit", "divideBy10"],
            // the schedule: one datapoint for all periods
            [108, (), #{ from: |v, meta| schedule_from(v) }],
            [108, "weekday_1_hour", #{ to: |v, meta| schedule_to("weekday_1_hour", v) }],
            [108, "weekday_1_minute", #{ to: |v, meta| schedule_to("weekday_1_minute", v) }],
            [108, "weekday_1_temp", #{ to: |v, meta| schedule_to("weekday_1_temp", v) }],
            [108, "weekday_2_hour", #{ to: |v, meta| schedule_to("weekday_2_hour", v) }],
            [108, "weekday_2_minute", #{ to: |v, meta| schedule_to("weekday_2_minute", v) }],
            [108, "weekday_2_temp", #{ to: |v, meta| schedule_to("weekday_2_temp", v) }],
            [108, "weekday_3_hour", #{ to: |v, meta| schedule_to("weekday_3_hour", v) }],
            [108, "weekday_3_minute", #{ to: |v, meta| schedule_to("weekday_3_minute", v) }],
            [108, "weekday_3_temp", #{ to: |v, meta| schedule_to("weekday_3_temp", v) }],
            [108, "weekday_4_hour", #{ to: |v, meta| schedule_to("weekday_4_hour", v) }],
            [108, "weekday_4_minute", #{ to: |v, meta| schedule_to("weekday_4_minute", v) }],
            [108, "weekday_4_temp", #{ to: |v, meta| schedule_to("weekday_4_temp", v) }],
            [108, "weekday_5_hour", #{ to: |v, meta| schedule_to("weekday_5_hour", v) }],
            [108, "weekday_5_minute", #{ to: |v, meta| schedule_to("weekday_5_minute", v) }],
            [108, "weekday_5_temp", #{ to: |v, meta| schedule_to("weekday_5_temp", v) }],
            [108, "weekday_6_hour", #{ to: |v, meta| schedule_to("weekday_6_hour", v) }],
            [108, "weekday_6_minute", #{ to: |v, meta| schedule_to("weekday_6_minute", v) }],
            [108, "weekday_6_temp", #{ to: |v, meta| schedule_to("weekday_6_temp", v) }],
            [108, "weekend_1_hour", #{ to: |v, meta| schedule_to("weekend_1_hour", v) }],
            [108, "weekend_1_minute", #{ to: |v, meta| schedule_to("weekend_1_minute", v) }],
            [108, "weekend_1_temp", #{ to: |v, meta| schedule_to("weekend_1_temp", v) }],
            [108, "weekend_2_hour", #{ to: |v, meta| schedule_to("weekend_2_hour", v) }],
            [108, "weekend_2_minute", #{ to: |v, meta| schedule_to("weekend_2_minute", v) }],
            [108, "weekend_2_temp", #{ to: |v, meta| schedule_to("weekend_2_temp", v) }],
        ]),
    ],
});

// The schedule's keys, in the order of its bytes
fn schedule_keys() {
    let keys = [];
    for n in 1..=6 { keys += [`weekday_${n}_hour`, `weekday_${n}_minute`, `weekday_${n}_temp`]; }
    for n in 1..=2 { keys += [`weekend_${n}_hour`, `weekend_${n}_minute`, `weekend_${n}_temp`]; }
    keys
}

// The schedule last reported or set, as bytes. As in herdsman (`globalThis.zhtS01ScheduleCache`)
// all thermostats of this model share it.
fn cached_schedule() {
    store_get("zhtS01ScheduleCache", "schedule", [
        6, 0, 20, 8, 0, 16, 11, 30, 20, 12, 30, 16, 17, 0, 20, 22, 0, 16,
        8, 0, 20, 23, 0, 16,
    ])
}

fn schedule_from(v) {
    if v.len() < 24 { return (); }
    let bytes = v.extract(0, 24);
    store_put("zhtS01ScheduleCache", "schedule", bytes);
    let result = #{};
    let i = 0;
    for key in schedule_keys() {
        result[key] = bytes[i];
        i += 1;
    }
    result
}

fn schedule_to(key, value) {
    let schedule = cached_schedule();
    schedule[schedule_keys().index_of(key)] = value;
    store_put("zhtS01ScheduleCache", "schedule", schedule);
    // `cache[..] || 20`: a temperature of 0 is sent as 20
    buffer::from(schedule.map(|v, i| if js_truthy(v) { v } else if i % 3 == 2 { 20 } else { 0 }))
}
