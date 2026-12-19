// Namron 4512791 — Namron Simplify Zigbee dimmer (1/2-polet / Zigbee / BT)
// Port of the zigbee-herdsman-converters definition (src/devices/namron.ts, "4512791").

fn clamp(value, low, high) { if value < low { low } else if value > high { high } else { value } }
fn percent_to_level(percent) { clamp(math_round(percent / 100.0 * 254), 1.0, 254.0) }
fn level_to_percent(level) { clamp(math_round(level / 254.0 * 100), 1.0, 100.0) }

// tzLocalSimplifyDimmer4512791.min_brightness / max_brightness: the device refuses the (off-spec)
// write of minLevel / maxLevel with NOT_AUTHORIZED without a read before it
fn limit(key, id, attribute, percents, levels) {
    let read = zcl::read("genLevelCtrl", [attribute]);
    #{ key: [key],
       convert_set: |k, value, meta| {
           let percent = js_number(value);
           if percent.is_nan() || percent < percents[0] || percent > percents[1] {
               throw `${k} must be ${percents[0]}..${percents[1]} (%)`;
           }
           let level = clamp(percent_to_level(percent), levels[0].to_float(), levels[1].to_float());
           let state = #{};
           state[k] = level_to_percent(level);
           #{ actions: [read, zcl::write("genLevelCtrl", id, "uint8", level)], state: state }
       },
       convert_get: |k, meta| [read] }
}

device(#{
    zigbee_model: ["4512791"],
    model: "4512791",
    vendor: "Namron",
    description: "Namron Simplify Zigbee dimmer (1/2-polet / Zigbee / BT)",
    ota: true,

    exposes: [
        e::light().with_brightness(),
        e::numeric("min_brightness", access::ALL).with_unit("%").with_description("Minimum brightness in % (1–50%). Written to device minLevel (0x0002).").with_category("config").with_value_min(1).with_value_max(50),
        e::numeric("max_brightness", access::ALL).with_unit("%").with_description("Maximum brightness in % (51–100%). Written to device maxLevel (0x0003).").with_category("config").with_value_min(51).with_value_max(100),
        e::numeric("dimming_speed", access::ALL).with_unit("s").with_description("Default dimming time in seconds (1–10s). Written to device defaultMoveRate (0x0014).").with_category("config").with_value_min(1).with_value_max(10),
        e::numeric("start_brightness", access::ALL).with_description("Default brightness at power-on/startup (1–254). Written to device onLevel (0x0011).").with_category("config").with_value_min(1).with_value_max(254),
        e::enum_("startup_on_off", access::ALL, ["off", "on", "toggle", "previous"]).with_description("On/Off state at power-on/startup.").with_category("config"),
        e::enum_("dimmer_mode", access::STATE, ["trailing_edge", "leading_edge"]).with_description("Dimmer type: trailing edge (RC) or leading edge (RL). Set via Namron Simplify Hub/app."),
    ],

    from_zigbee: [
        fz::on_off(),
        fz::brightness(),
        fz::electrical_measurement(),
        fz::metering(),
        #{ cluster: "genLevelCtrl", types: ["attributeReport", "readResponse"],
           convert: |msg, meta| {
               let data = msg.data;
               let result = #{};
               // a report may carry stale values of minLevel / maxLevel
               if data.minLevel != () && msg.type == "readResponse" { result.min_brightness = level_to_percent(data.minLevel); }
               if data.maxLevel != () && msg.type == "readResponse" { result.max_brightness = level_to_percent(data.maxLevel); }
               if data.onLevel != () { result.start_brightness = data.onLevel; }
               if data.defaultMoveRate != () { result.dimming_speed = data.defaultMoveRate; }
               let mode = data["45056"];
               if mode != () { result.dimmer_mode = if mode == 0 { "trailing_edge" } else { "leading_edge" }; }
               result
           } },
        #{ cluster: "genOnOff", types: ["attributeReport", "readResponse"],
           convert: |msg, meta| {
               let v = msg.data.startUpOnOff;
               if v == () { return #{}; }
               #{ startup_on_off: switch v { 0 => "off", 1 => "on", 2 => "toggle", 255 => "previous", _ => js_string(v) } }
           } },
    ],
    to_zigbee: [
        tz::light_onoff_brightness(),
        limit("min_brightness", 0x0002, "minLevel", [1, 50], [1, 127]),
        limit("max_brightness", 0x0003, "maxLevel", [51, 100], [127, 254]),
        #{ key: ["dimming_speed"],
           convert_set: |key, value, meta| {
               let s = js_number(value);
               if s.is_nan() || s < 1 || s > 10 { throw "dimming_speed must be 1..10 seconds"; }
               #{ actions: [zcl::write("genLevelCtrl", 0x0014, "uint8", s)], state: #{ dimming_speed: s } }
           },
           convert_get: |key, meta| [zcl::read("genLevelCtrl", ["defaultMoveRate"])] },
        #{ key: ["start_brightness"],
           convert_set: |key, value, meta| {
               let level = math_round(value);
               if level.is_nan() { throw "start_brightness must be 1..254"; }
               level = clamp(level, 1.0, 254.0);
               #{ actions: [zcl::write("genLevelCtrl", 0x0011, "uint8", level)], state: #{ start_brightness: level } }
           },
           convert_get: |key, meta| [zcl::read("genLevelCtrl", ["onLevel"])] },
        #{ key: ["startup_on_off"],
           convert_set: |key, value, meta| {
               let raw = switch value { "off" => 0, "on" => 1, "toggle" => 2, "previous" => 255, _ => js_parse_int(value) };
               // Node writes NaN as 0
               if type_of(raw) == "f64" && raw.is_nan() { raw = 0; }
               #{ actions: [zcl::write("genOnOff", [["startUpOnOff", raw]])], state: #{ startup_on_off: value } }
           },
           convert_get: |key, meta| [zcl::read("genOnOff", ["startUpOnOff"])] },
    ],

    extend: [
        electricity_meter(#{ power: #{ multiplier: 1, divisor: 10 }, voltage: #{ multiplier: 1, divisor: 10 }, current: #{ multiplier: 1, divisor: 100 }, energy: #{ multiplier: 1, divisor: 100 } }),
    ],

    configure: [
        zcl::read("genOnOff", ["startUpOnOff"], #{ endpoint: 1 }),
        zcl::attempt([
            zcl::read("genLevelCtrl", ["minLevel", "maxLevel", "onLevel", "defaultMoveRate"], #{ endpoint: 1 }),
            zcl::read("genLevelCtrl", [0xb000], #{ endpoint: 1 }),
        ]),
    ],
});
