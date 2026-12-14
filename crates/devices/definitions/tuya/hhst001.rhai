// HeatHUB HHST001 — Fan coil thermostat
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "HHST001").

// `hhst001DeadzoneScale`
fn deadzone_scale(device) {
    if device.manufacturer_name in ["_TZE284_6l44ypoc", "_TZE284_qvmmpbye"] { 10.0 } else { 1.0 }
}

// The `thermostatScheduleDayMultiDPWithDayNumber` options of a unit
fn schedule_unit(day, unit) {
    if unit == "fahrenheit" {
        #{ day: day, scale: 1, min_temperature: 32, max_temperature: 104 }
    } else {
        #{ day: day, max_temperature: 45 }
    }
}

// `hhst001Schedule(day)`: the unit is datapoint 46 of the same message, else the state's
fn schedule(day) {
    #{
        from: |v, meta| {
            let unit = meta.state.temperature_scale;
            for dp in meta.msg?.data?.dpValues ?? [] {
                if dp.dp == 46 {
                    unit = if tuya::dp_value(dp) == 1 { "fahrenheit" } else { "celsius" };
                    break;
                }
            }
            tuya::schedule_day_from(v, schedule_unit(day, unit))
        },
        to: |v, meta| {
            let unit = meta.message.temperature_scale ?? meta.state.temperature_scale;
            if unit != "celsius" && unit != "fahrenheit" {
                throw "Select a temperature unit and wait for its report before editing a schedule";
            }
            tuya::schedule_day_to(v, schedule_unit(day, unit))
        },
    }
}

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_q12rv9gj" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_zgisddrg" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_6l44ypoc" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_ksqviprv" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_qvmmpbye" },
    ],
    model: "HHST001",
    vendor: "HeatHUB",
    description: "Fan coil thermostat",

    exposes: |device, options| {
        let step = 1 / deadzone_scale(device);
        let example = "06:00/20.0 12:00/20.0 18:00/20.0 22:00/20.0";
        let list = [
            e::binary("state", access::STATE_SET, "ON", "OFF").with_description("Turn the thermostat ON/OFF"),
            e::climate().with_local_temperature(access::STATE, "Current temperature measured on the device").with_system_mode(["cool", "heat", "fan_only"], access::STATE_SET, "Mode of this device").with_setpoint("current_heating_setpoint", 5, 45, 0.5, access::STATE_SET).with_fan_mode(["auto", "high", "medium", "low", "off"], access::STATE_SET, "Mode of the fan").with_local_temperature_calibration(-9, 9, 0.1, access::STATE_SET),
            e::numeric("deadzone_temperature", access::STATE_SET).with_value_max(5).with_value_min(step).with_value_step(step).with_preset("default", 1, "Default value").with_description("The difference between the local temperature that triggers heating and the set temperature"),
            e::numeric("min_temperature", access::STATE_SET).with_unit("°C").with_description("Minimum temperature").with_value_min(5).with_value_max(15),
            e::numeric("max_temperature", access::STATE_SET).with_unit("°C").with_description("Maximum temperature").with_value_min(35).with_value_max(45),
            e::child_lock(),
            e::humidity(),
            e::enum_("manual_mode", access::STATE_SET, ["Auto", "Manual", "Temporary"]).with_description("Schedule, manual or temporary mode"),
            e::enum_("temperature_scale", access::STATE_SET, ["celsius", "fahrenheit"]).with_description("Display and schedule unit: Celsius 5–45 °C or Fahrenheit 32–104 °F. Schedules are stored separately. Examples use Celsius."),
        ];
        for day in ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"] {
            list.push(e::text(`schedule_${day}`, access::STATE_SET).with_description(`Schedule for ${day}, example: "${example}"`));
        }
        list + [
            e::binary("water_drop_switch", access::STATE_SET, "ON", "OFF").with_description("Water-drop switch"),
            e::numeric("day_standby_brightness", access::STATE_SET).with_value_min(0).with_value_max(8).with_description("Daytime standby brightness"),
            e::numeric("night_standby_brightness", access::STATE_SET).with_value_min(0).with_value_max(8).with_description("Nighttime standby brightness"),
            e::numeric("humidity_calibration", access::STATE_SET).with_value_min(-9).with_value_max(9).with_description("Humidity calibration, each step is 3%"),
            e::enum_("lock_mode", access::STATE_SET, ["semi_locked", "full_locked"]).with_description("Child lock mode"),
        ]
    },

    extend: [
        tuya::base(#{ time_start: "1970" }),
        tuya::datapoints([
            [1, "state", "onOff"],
            [2, "system_mode", #{ lookup: #{ "cool": tuya::enum_(0), "heat": tuya::enum_(1), "fan_only": tuya::enum_(2) } }],
            [16, "current_heating_setpoint", "divideBy10"],
            [19, "max_temperature", #{ from: |v, meta| if v >= 35 && v <= 45 { v } else { v / 10.0 }, to: |v, meta| math_round(v * 10) }],
            [18, "max_temperature_f", "raw"],
            [20, "min_temperature_f", "raw"],
            [21, "local_temperature_f", "raw"],
            [24, "local_temperature", "divideBy10"],
            [26, "min_temperature", #{ from: |v, meta| if v >= 5 && v <= 15 { v } else { v / 10.0 }, to: |v, meta| math_round(v * 10) }],
            [102, "local_temperature_calibration", "divideBy10"],
            [103, "local_temperature_calibration_f", "raw"],
            [104, "deadzone_temperature", #{ from: |v, meta| v / deadzone_scale(meta.device), to: |v, meta| math_round(v * deadzone_scale(meta.device)) }],
            [105, "deadzone_temperature_f", "raw"],
            [28, "fan_mode", #{ lookup: #{ "auto": tuya::enum_(0), "high": tuya::enum_(1), "medium": tuya::enum_(2), "low": tuya::enum_(3), "off": tuya::enum_(4) } }],
            [40, "child_lock", "lockUnlock"],
            [44, "current_heating_setpoint_f", "raw"],
            [46, "temperature_scale", "temperatureUnitEnum"],
            [101, "manual_mode", #{ lookup: #{ "Auto": tuya::enum_(0), "Manual": tuya::enum_(1), "Temporary": tuya::enum_(2) } }],
            [106, "schedule_sunday", schedule(7), #{ optimistic: false }],
            [107, "schedule_saturday", schedule(6), #{ optimistic: false }],
            [108, "schedule_friday", schedule(5), #{ optimistic: false }],
            [109, "schedule_thursday", schedule(4), #{ optimistic: false }],
            [110, "schedule_wednesday", schedule(3), #{ optimistic: false }],
            [111, "schedule_tuesday", schedule(2), #{ optimistic: false }],
            [112, "schedule_monday", schedule(1), #{ optimistic: false }],
            [113, "humidity", "raw"],
            [114, "water_drop_switch", "onOff"],
            [115, "day_standby_brightness", "raw"],
            [116, "night_standby_brightness", "raw"],
            [117, "humidity_calibration", "raw"],
            [119, "lock_mode", #{ lookup: #{ "semi_locked": tuya::enum_(0), "full_locked": tuya::enum_(1) } }],
        ]),
    ],
});
