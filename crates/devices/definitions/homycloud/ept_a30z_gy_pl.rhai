// HomyCloud EPT-A30Z/GY-PL — 3-in-1 thermostat (AC, fresh air and floor heating)
// Port of the zigbee-herdsman-converters definition (src/devices/homycloud.ts, "EPT-A30Z/GY-PL").

const AC_MODES = ["auto", "cool", "heat", "dry", "fan_only"];

// The AC power (datapoint 1) and mode (datapoint 4) after this message: herdsman keeps them in
// `meta.state.ac_power` / `ac_mode`, which it publishes with the message.
fn ac_after(meta) {
    let power = meta.state.ac_power;
    let mode = meta.state.ac_mode;
    for entry in meta.msg?.data?.dpValues ?? [] {
        if entry.dp == 1 { power = tuya::dp_value(entry); }
        if entry.dp == 4 {
            let v = tuya::dp_value(entry);
            mode = if v >= 0 && v < global::AC_MODES.len() { global::AC_MODES[v] } else { () };
        }
    }
    #{ ac_power: power, ac_mode: mode }
}

// `acSystemMode`: AC power and mode as one `system_mode_ac`, powered off is `off`
fn ac_system_mode(ac) {
    if ac.ac_power == false { "off" } else { ac.ac_mode ?? "cool" }
}

fn ac_from(key) {
    #{ from: |v, meta| {
        let ac = ac_after(meta);
        let result = #{ system_mode_ac: ac_system_mode(ac) };
        result[key] = ac[key];
        result
    } }
}

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_urvgsb2x" },
    ],
    model: "EPT-A30Z/GY-PL",
    vendor: "HomyCloud",
    description: "3-in-1 thermostat (AC, fresh air and floor heating)",
    ota: true,
    endpoints: #{ ac: 1, floor: 1, fresh_air: 1 },
    multi_endpoint: true,

    exposes: [
        e::climate().with_setpoint("current_heating_setpoint", 16, 32, 0.5, access::STATE_SET).with_local_temperature(access::STATE, "Current temperature measured on the device").with_system_mode(["off", "auto", "cool", "heat", "dry", "fan_only"], access::STATE_SET, "Mode of this device").with_fan_mode(["low", "medium", "high", "auto"], access::STATE_SET, "Mode of the fan").with_endpoint("ac"),
        e::climate().with_setpoint("current_heating_setpoint", 16, 32, 0.5, access::STATE_SET).with_local_temperature(access::STATE, "Current temperature measured on the device").with_system_mode(["off", "heat"], access::STATE_SET, "Mode of this device").with_endpoint("floor"),
        e::switch_().set_access("state", access::STATE_SET).with_endpoint("fresh_air"),
        e::enum_("fresh_air_speed", access::STATE_SET, ["low", "medium", "high"]).with_description("Fresh air fan speed"),
        e::binary("master_power", access::STATE_SET, "ON", "OFF").with_description("Master power for all HVAC systems"),
        e::binary("frost_protection", access::STATE_SET, "ON", "OFF").with_description("Low temperature frost protection"),
        e::enum_("display_page", access::STATE_SET, ["ac", "fresh_air", "floor"]).with_description("Active page on the screen"),
        e::action(["screen_wake"]),
        e::enum_("backlight_state", access::STATE_SET, ["full", "low", "off"]).with_description("Idle backlight brightness").with_category("config"),
        e::enum_("backlight_timeout", access::STATE_SET, ["always_on", "10s", "30s", "1min", "5min", "10min", "30min"]).with_description("Backlight idle timeout").with_category("config"),
        e::enum_("system_config", access::STATE_SET, ["AC", "HE", "AH", "NF", "AN", "NH", "AL"]).with_description("Enabled HVAC system combination").with_category("config"),
    ],

    extend: [
        tuya::base(#{ time_start: "1970" }),
        tuya::datapoints([
            [1, (), ac_from("ac_power")],
            [1, "system_mode_ac", #{ to: |v, meta| {
                let allowed = ["off"] + global::AC_MODES;
                if !allowed.contains(v) {
                    throw `'${v}' not allowed, choose between: ${allowed.reduce(|s, m| if s == () { m } else { `${s},${m}` })}`;
                }
                let actions = [tuya::send_dp(1, tuya::DP_BOOL, v != "off", #{ seq: 1 })];
                if v != "off" {
                    actions.push(tuya::send_dp(4, tuya::DP_ENUM, global::AC_MODES.index_of(v), #{ seq: 1 }));
                }
                actions
            } }],
            [2, "current_heating_setpoint_ac", "divideBy10"],
            [3, (), #{ from: |v, meta| #{ local_temperature_ac: v / 10.0, local_temperature_floor: v / 10.0 } }],
            [4, (), ac_from("ac_mode")],
            [5, "fan_mode_ac", #{ lookup: #{ "low": tuya::enum_(0), "medium": tuya::enum_(1), "high": tuya::enum_(2), "auto": tuya::enum_(3) } }],
            [101, "master_power", "onOff"],
            [102, "frost_protection", "onOff"],
            [103, "backlight_state", #{ lookup: #{ "full": tuya::enum_(0), "low": tuya::enum_(1), "off": tuya::enum_(2) } }],
            [104, "backlight_timeout", #{ lookup: #{ "always_on": tuya::enum_(0), "10s": tuya::enum_(1), "30s": tuya::enum_(2), "1min": tuya::enum_(3), "5min": tuya::enum_(4), "10min": tuya::enum_(5), "30min": tuya::enum_(6) } }],
            [105, "state_fresh_air", "onOff"],
            [106, "fresh_air_speed", #{ lookup: #{ "low": tuya::enum_(0), "medium": tuya::enum_(1), "high": tuya::enum_(2) } }],
            [107, "display_page", #{ lookup: #{ "ac": tuya::enum_(0), "fresh_air": tuya::enum_(1), "floor": tuya::enum_(2) } }],
            [108, "system_mode_floor", #{ lookup: #{ "heat": true, "off": false } }],
            [109, "current_heating_setpoint_floor", "divideBy10"],
            [111, "system_config", #{ lookup: #{ "AC": tuya::enum_(0), "HE": tuya::enum_(1), "AH": tuya::enum_(2), "NF": tuya::enum_(3), "AN": tuya::enum_(4), "NH": tuya::enum_(5), "AL": tuya::enum_(6) } }],
            [210, "action", #{ lookup: #{ "screen_wake": 1 }, fallback: () }],
        ]),
    ],
});
