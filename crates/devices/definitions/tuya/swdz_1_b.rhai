// Nova Digital SWDZ-1-B — 1 gang Zigbee touch dimmer switch
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "SWDZ-1-B").

// `Math.max(low, Math.min(high, Number(v) || fallback))`
fn clamp_or(v, low, high, fallback) {
    let n = js_number(v);
    if !js_truthy(n) { n = fallback; }
    if n < low { low } else if n > high { high } else { n }
}

// convLocal.novaDigitalToDmBrightness: the dimmer's 10..1000 to 0..254
fn to_dm_brightness() {
    #{
        from: |v, meta| math_round((clamp_or(v, 10, 1000, 10) - 10) * 254 / 990.0),
        to: |v, meta| math_round(10 + clamp_or(v, 0, 254, 0) * 990 / 254.0),
    }
}

// convLocal.novaDigitalToDmBrightnessPercent: 10..1000 to 1..100 %
fn to_dm_brightness_percent() {
    #{
        from: |v, meta| math_round(clamp_or(v, 10, 1000, 10) / 10.0),
        to: |v, meta| math_round(clamp_or(v, 1, 100, 1) * 10.0),
    }
}

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE28C1000000_1co7rppm" },
    ],
    model: "SWDZ-1-B",
    vendor: "Nova Digital",
    description: "1 gang Zigbee touch dimmer switch",

    exposes: [
        e::light().with_brightness(),
        e::numeric("brightness_min", access::STATE_SET).with_unit("%").with_description("Minimum brightness limit").with_value_min(1).with_value_max(100).with_value_step(1),
        e::numeric("brightness_max", access::STATE_SET).with_unit("%").with_description("Maximum brightness limit").with_value_min(1).with_value_max(100).with_value_step(1),
        e::enum_("light_type", access::STATE_SET, ["led", "incandescent", "halogen"]).with_description("Type of connected light load"),
        e::enum_("power_on_behavior", access::STATE_SET, ["off", "on", "previous"]).with_label("Power-on behavior").with_description("Controls the behavior when the device is powered on after power loss").with_category("config"),
        e::numeric("countdown", access::STATE_SET).with_unit("s").with_description("Countdown timer").with_value_min(0).with_value_max(86400).with_value_step(1),
    ],

    extend: [
        tuya::base(#{ time_start: "1970" }),
        tuya::datapoints([
            [1, "state", "onOff", #{ skip: "state_on_and_brightness_present" }],
            [2, "brightness", to_dm_brightness()],
            [3, "brightness_min", to_dm_brightness_percent()],
            [4, "light_type", #{ lookup: #{ "led": tuya::enum_(0), "incandescent": tuya::enum_(1), "halogen": tuya::enum_(2) } }],
            [5, "brightness_max", to_dm_brightness_percent()],
            [6, "countdown", "raw"],
            [14, "power_on_behavior", "powerOnBehaviorEnum"],
        ]),
    ],
});
