// ENGO E40 — Zigbee smart thermostat
// Port of the zigbee-herdsman-converters definition (src/devices/engo.ts, "E40").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_lnxdk2ch" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_glk6viwg" },
    ],
    model: "E40",
    vendor: "ENGO",
    description: "Zigbee smart thermostat",

    options: [
        e::binary("expose_device_state", access::SET, true, false).with_description("Expose device power state as a separate property when enabled. Restart z2m after changing this setting."),
    ],

    exposes: |device, options| {
        let exposes = [
            e::climate().with_system_mode(["off", "heat", "cool"], access::STATE_SET, "Mode of this device").with_setpoint("current_heating_setpoint", 5, 45, 0.5, access::STATE_SET).with_local_temperature(access::STATE, "Current temperature measured on the device").with_local_temperature_calibration(-3.5, 3.5, 0.5, access::STATE_SET).with_running_state(["idle", "heat", "cool"], access::STATE, "The current running state").with_preset(["manual", "schedule", "frost"], "Mode of this device (similar to system_mode)"),
            e::numeric("backlight", access::STATE_SET).with_unit("%").with_description("Backlight brightness").with_value_min(0).with_value_max(100).with_value_step(10),
            e::enum_("sensor_error", access::STATE, ["Normal", "E1", "E2"]),
            e::child_lock(),
            e::binary("temperature_set_enabled_while_blocked", access::STATE_SET, "ON", "OFF").with_label("Enable temperature control during child lock").with_description("Option to control temperature buttons while child lock is enabled. (Available only in newer version of regulator software)."),
            e::enum_("relay_mode", access::STATE_SET, ["NO", "NC", "OFF"]),
            e::enum_("sensor_choose", access::STATE_SET, ["internal", "all", "external"]),
            e::enum_("control_algorithm", access::STATE_SET, ["TPI_UFH", "TPI_RAD", "TPI_ELE", "HIS_02", "HIS_04", "HIS_06", "HIS_08", "HIS_10", "HIS_20", "HIS_30", "HIS_40"]),
            e::numeric("frost_set", access::STATE_SET).with_unit("°C").with_value_min(5).with_value_max(17).with_value_step(0.5),
            e::enum_("valve_protection", access::STATE_SET, ["off", "on", "anti_stop"]).with_label("Valve Protection").with_description("Prevents valve blockage during long periods of inactivity."),
            e::enum_("comfort_warm_floor", access::STATE_SET, ["OFF", "LEVEL1", "LEVEL2", "LEVEL3", "LEVEL4", "LEVEL5"]).with_description("Automatically warms the floor every 60 minutes for 7, 11, 15, 19 or 23 minutes according to the level number."),
            e::numeric("max_temperature", access::STATE_SET).with_unit("°C").with_description("Maximum temperature").with_value_min(5).with_value_max(45),
            e::numeric("min_temperature", access::STATE_SET).with_unit("°C").with_description("Minimum temperature").with_value_min(5).with_value_max(45),
            e::text("schedule_monday", access::STATE_SET),
            e::text("schedule_tuesday", access::STATE_SET),
            e::text("schedule_wednesday", access::STATE_SET),
            e::text("schedule_thursday", access::STATE_SET),
            e::text("schedule_friday", access::STATE_SET),
            e::text("schedule_saturday", access::STATE_SET),
            e::text("schedule_sunday", access::STATE_SET),
            e::numeric("delta_t_rcwc_alg", access::STATE_SET).with_label("Delta RCWC Algorithm").with_unit("°C").with_description("Defines how fast the TRV will react on temperature change. Defaults to 2.0").with_value_min(0.5).with_value_max(5).with_value_step(0.5),
            e::enum_("device_pair_state", access::STATE, ["none", "commutation_center", "trv"]).with_label("Device Pair State").with_description("Defines paired devices type: None, Commutation Center or TRV"),
            e::battery().with_description("Battery percentage of the paired TRV (can take up to 24 hours after pairing/restarting to appear)"),
            e::numeric("trv_latest_firmware", access::STATE).with_label("TRV Latest Firmware").with_description("Shows TRV latest firmware version"),
            e::numeric("trv_firmware", access::STATE).with_label("TRV Current Firmware").with_description("Shows TRV current firmware version for paired TRV"),
        ];
        if options.expose_device_state == true {
            exposes.insert(0, e::binary("state", access::STATE_SET, "ON", "OFF").with_description("Turn the thermostat ON or OFF"));
        }
        exposes
    },

    extend: [
        tuya::base(#{ force_time_updates: true, time_start: "1970" }),
        tuya::datapoints([
            [1, "state", #{ power_state: "heat" }],
            [2, "system_mode", #{ powered_mode: ["heat", "cool"], fallback: "heat" }],
            [3, "running_state", #{ lookup: #{ "heat": tuya::enum_(2), "cool": tuya::enum_(3), "idle": tuya::enum_(4), "idle_0": tuya::enum_(0) } }],
            [16, "current_heating_setpoint", "divideBy10"],
            [19, "max_temperature", "divideBy10"],
            [24, "local_temperature", "divideBy10"],
            [26, "min_temperature", "divideBy10"],
            [27, "local_temperature_calibration", #{
                from: |v, meta| (if v > 0x7fffffff { v - 0x100000000 } else { v }) / 10.0,
                to: |v, meta| {
                    let value = math_round(v * 10);
                    if value < 0 { value + 0x100000000 } else { value }
                },
            }],
            [35, "battery", "raw"],
            [40, "child_lock", "lockUnlock"],
            [43, "sensor_choose", #{ lookup: #{ "internal": tuya::enum_(0), "all": tuya::enum_(1), "external": tuya::enum_(2) } }],
            [44, "backlight", "raw"],
            [45, "comfort_warm_floor", #{ lookup: #{ "OFF": tuya::enum_(0), "LEVEL1": tuya::enum_(1), "LEVEL2": tuya::enum_(2), "LEVEL3": tuya::enum_(3), "LEVEL4": tuya::enum_(4), "LEVEL5": tuya::enum_(5) } }],
            [58, "preset", #{ lookup: #{ "manual": tuya::enum_(0), "schedule": tuya::enum_(1), "frost": tuya::enum_(3) } }],
            [101, "control_algorithm", #{ lookup: #{ "TPI_UFH": tuya::enum_(0), "TPI_RAD": tuya::enum_(1), "TPI_ELE": tuya::enum_(2), "HIS_02": tuya::enum_(3), "HIS_04": tuya::enum_(4), "HIS_06": tuya::enum_(5), "HIS_08": tuya::enum_(6), "HIS_10": tuya::enum_(7), "HIS_20": tuya::enum_(8), "HIS_30": tuya::enum_(9), "HIS_40": tuya::enum_(10) } }],
            [102, "delta_t_rcwc_alg", "divideBy10"],
            [103, "device_pair_state", #{ lookup: #{ "none": tuya::enum_(0), "commutation_center": tuya::enum_(1), "trv": tuya::enum_(2) } }],
            [105, "temperature_set_enabled_while_blocked", "onOff"],
            [106, "frost_set", "divideBy10"],
            [107, "valve_protection", #{ lookup: #{ "off": tuya::enum_(0), "on": tuya::enum_(1), "anti_stop": tuya::enum_(2) } }],
            [108, "relay_mode", #{ lookup: #{ "NO": tuya::enum_(0), "NC": tuya::enum_(1), "OFF": tuya::enum_(2) } }],
            [109, "schedule_monday", #{ schedule_day: 1, transitions: 4 }],
            [110, "schedule_tuesday", #{ schedule_day: 2, transitions: 4 }],
            [111, "schedule_wednesday", #{ schedule_day: 3, transitions: 4 }],
            [112, "schedule_thursday", #{ schedule_day: 4, transitions: 4 }],
            [113, "schedule_friday", #{ schedule_day: 5, transitions: 4 }],
            [114, "schedule_saturday", #{ schedule_day: 6, transitions: 4 }],
            [115, "schedule_sunday", #{ schedule_day: 7, transitions: 4 }],
            [120, "sensor_error", #{ lookup: #{ "normal": tuya::enum_(0), "E1": tuya::enum_(1), "E2": tuya::enum_(2) } }],
            [136, "trv_latest_firmware", "divideBy10"],
            [137, "trv_firmware", "raw"],
        ]),
    ],
});
