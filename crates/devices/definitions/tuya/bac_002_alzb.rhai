// Tuya BAC-002-ALZB — FCU thermostat temperature controller
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "BAC-002-ALZB").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_dzuqwsyg" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_dzuqwsyg" },
    ],
    model: "BAC-002-ALZB",
    vendor: "Tuya",
    description: "FCU thermostat temperature controller",
    publish_duplicate_transaction: true,
    white_label: [
        #{ vendor: "Tuya", model: "BAC-003", description: "FCU thermostat temperature controller", fingerprint: [#{ manufacturer_name: "_TZE204_dzuqwsyg" }] },
    ],

    options: [
        e::enum_("control_sequence_of_operation", access::SET, ["cooling_only", "cooling_and_heating"]).with_label("Device Configuration").with_description("Report either cooling and fan or cooling, heating and fan capability."),
        e::binary("expose_device_state", access::SET, true, false).with_label("Expose device switch").with_description("Expose a separate on/off switch, instead of including it in system mode."),
        e::binary("wake_before_power_transition", access::SET, true, false).with_label("Wake before Power Transition").with_description("Send a wake-up command before turning the device on or/off, required for some firmware revisions."),
    ],

    exposes: |device, options| {
        let modes = ["off", "cool", "heat", "fan_only"];
        // a cooling only configuration has no heat mode
        if options.control_sequence_of_operation == "cooling_only" { modes.remove(2); }
        let exposes = [
            e::climate().with_local_temperature(access::STATE, "Current temperature measured on the device").with_system_mode(modes, access::STATE_SET, "Mode of this device").with_fan_mode(["low", "medium", "high", "auto"], access::STATE_SET, "Mode of the fan").with_setpoint("current_heating_setpoint", 5, 35, 1, access::STATE_SET).with_preset(["auto", "manual"], "Mode of this device (similar to system_mode)").with_local_temperature_calibration(-9, 9, 1, access::STATE_SET),
            e::child_lock(),
            e::numeric("max_temperature", access::STATE_SET).with_unit("°C").with_description("Maximum temperature").with_value_min(35).with_value_max(45),
            e::numeric("deadzone_temperature", access::STATE_SET).with_unit("°C").with_value_min(0).with_value_max(5),
            e::text("schedule_text", access::STATE_SET).with_description("Weekly schedule in the format \"HH:MM/TT HH:MM/TT ...\".\n                    Example for 12 segments:\n                    \"06:00/20 11:30/21 13:30/22 17:30/23 06:00/24 12:00/23 14:30/22 17:30/21 06:00/19 12:30/20 14:30/21 18:30/20\".\n                    Each segment contains:\n                    - HH:MM: Time in 24-hour format.\n                    - TT: Temperature in °C.\n                    Ensure all 12 segments are defined and separated by spaces."),
        ];
        if options.expose_device_state == true {
            exposes.insert(0, e::binary("state", access::STATE_SET, "ON", "OFF").with_description("Turn the thermostat ON or OFF"));
        }
        exposes
    },

    extend: [
        tuya::base(#{ force_time_updates: true, time_start: "1970" }),
        tuya::datapoints([
            [1, "state", #{ power_state: "cool" }],
            [2, "system_mode", #{ powered_mode: ["cool", "heat", "fan_only"] }],
            [4, "preset", #{
                from: |v, meta| if js_truthy(v) { "manual" } else { "auto" },
                to: |v, meta| [tuya::send_dp(4, tuya::DP_BOOL, v == "manual")],
            }],
            [16, "current_heating_setpoint", "raw"],
            [19, "max_temperature", "raw"],
            [24, "local_temperature", "divideBy10"],
            [26, "deadzone_temperature", "raw"],
            [27, "local_temperature_calibration", "localTemperatureCalibration"],
            [28, "fan_mode", #{ lookup: #{ "low": tuya::enum_(0), "medium": tuya::enum_(1), "high": tuya::enum_(2), "auto": tuya::enum_(3) } }],
            [40, "child_lock", "lockUnlock"],
            [101, "schedule", #{ from: "weekSegments" }],  // also publishes `schedule_text`
            [202, "schedule_text", #{ to: "weekSegments" }],  // sent to datapoint 101
        ]),
    ],
});
