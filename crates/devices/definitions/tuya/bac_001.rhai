// Tuya BAC-001 — Heating/cooling thermostat with fan control
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "BAC-001").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_hpkusvom" },
    ],
    model: "BAC-001",
    vendor: "Tuya",
    description: "Heating/cooling thermostat with fan control",

    exposes: [
        e::climate().with_system_mode(["off", "cool", "heat", "fan_only"], access::STATE_SET, "Mode of this device").with_setpoint("current_heating_setpoint", 5, 35, 0.5, access::STATE_SET).with_local_temperature(access::STATE, "Current temperature measured on the device").with_local_temperature_calibration(-9, 9, 1, access::STATE_SET).with_fan_mode(["low", "medium", "high", "auto"], access::STATE_SET, "Mode of the fan"),
    ],

    extend: [
        tuya::base(#{ force_time_updates: true, time_start: "1970" }),
        tuya::datapoints([
            // the power; `system_mode` is the mode (datapoint 2) while it is on
            [1, (), #{ from: |v, meta| tuya::with_state(#{ system_mode: system_mode(v, meta.state.system_mode_device) }, #{ power_state_device: v }) }],
            [2, "system_mode", #{
                from: |v, meta| {
                    let mode = switch v { 0 => "cool", 1 => "heat", 2 => "fan_only" };
                    tuya::with_state(system_mode(meta.state.power_state_device, mode), #{ system_mode_device: mode })
                },
                to: |v, meta| {
                    let opts = #{ seq: 1 };
                    if v == "off" { return [tuya::send_dp(1, tuya::DP_BOOL, false, opts)]; }
                    let mode = get_from_lookup(v, [["cool", 0], ["heat", 1], ["fan_only", 2]]);
                    [tuya::send_dp(1, tuya::DP_BOOL, true, opts), tuya::send_dp(2, tuya::DP_ENUM, mode, opts)]
                },
            }],
            [16, "current_heating_setpoint", "divideBy10"],
            [24, "local_temperature", "divideBy10"],
            [27, "local_temperature_calibration", #{
                from: |v, meta| if v > 0x7fffffff { v - 0x100000000 } else { v },
                to: |v, meta| if v < 0 { 0x100000000 + v } else { v },
            }],
            [28, "fan_mode", #{ lookup: #{ "low": tuya::enum_(0), "medium": tuya::enum_(1), "high": tuya::enum_(2), "auto": tuya::enum_(3) } }],
        ]),
    ],
});

// bac001SystemMode
fn system_mode(power, mode) {
    if power == false { "off" } else if mode == () { "cool" } else { mode }
}
