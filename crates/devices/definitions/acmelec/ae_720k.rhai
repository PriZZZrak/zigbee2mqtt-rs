// ACMELEC AE-720K — Compatible with Daikin vrv system
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "AE-720K").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_mul9abs3" },
    ],
    model: "AE-720K",
    vendor: "ACMELEC",
    description: "Compatible with Daikin vrv system",

    exposes: [
        e::binary("state", access::STATE_SET, "ON", "OFF").with_description("Turn the thermostat ON/OFF"),
        e::climate().with_system_mode(["cool", "heat", "fan_only", "dry"], access::STATE_SET, "Mode of this device").with_setpoint("current_heating_setpoint", 16, 32, 1, access::STATE_SET).with_fan_mode(["low", "medium", "high", "auto"], access::STATE_SET, "Mode of the fan").with_local_temperature(access::STATE, "Current temperature measured on the device"),
        e::child_lock(),
    ],
    to_zigbee: [
        // the thermostat turns on at the second ON (like pressing ON twice on the device)
        #{ key: ["state"],
           convert_set: |key, value, meta| {
               if js_string(value).to_lower() != "on" {
                   return #{ actions: [tuya::send_dp(1, tuya::DP_BOOL, false)], state: #{ state: "OFF" } };
               }
               let on = tuya::send_dp(1, tuya::DP_BOOL, true);
               #{ actions: [on, zcl::wait(220), on], state: #{ state: "ON" } }
           } },
    ],

    extend: [
        tuya::base(#{ time_start: "2000" }),
        tuya::datapoints([
            [1, "state", "onOff"],
            [2, "system_mode", #{ lookup: #{ "cool": tuya::enum_(0), "heat": tuya::enum_(1), "fan_only": tuya::enum_(2), "dry": tuya::enum_(3) } }],
            [16, "current_heating_setpoint", "raw"],
            [28, "fan_mode", #{ lookup: #{ "low": tuya::enum_(0), "medium": tuya::enum_(1), "high": tuya::enum_(2), "auto": tuya::enum_(3) } }],
            [24, "local_temperature", #{ from: |v, meta| if is_number(v) && v > 60 { v / 10.0 } else { v }, to: "raw" }],
            [40, "child_lock", "lockUnlock"],
        ]),
    ],
});
