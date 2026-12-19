// herdsman's legacy converters of GIEX water valves (lib/legacy.ts `giexWaterValve`), shared by
// QT06_1 and QT06_2. Scripts use them with `import "local";`. Like herdsman they look up the
// model's quirks by the definition's model (`model.model`, `meta.mapped.model`), which is a white
// label's own model for a device matching its fingerprint (GX02 gets no QT06_2 quirk).

// Tuya datapoints (dataPoints.giexWaterValve)
fn giex_dp(name) {
    switch name {
        "mode" => 1,
        "state" => 2,
        "irrigation_start_time" => 101,
        "irrigation_end_time" => 102,
        "cycle_irrigation_num_times" => 103,
        "irrigation_target" => 104,
        "cycle_irrigation_interval" => 105,
        "current_temperature" => 106,
        "battery" => 108,
        "water_consumed" => 111,
        "last_irrigation_duration" => 114,
    }
}

// Whether `text` is two digits at most `max`.
fn two_digits(text, max) {
    if text.len() != 2 { return false; }
    let n = js_parse_int(text);
    n == n && text[0] >= '0' && text[0] <= '9' && text[1] >= '0' && text[1] <= '9' && n <= max
}

// `toLocalTime(time, "+08:00")`: a "HH:MM:SS" of GMT+8 in the local time zone (`toTimeString()`
// up to its first space); "Invalid" when `new Date("2000-01-01T<time>.000+08:00")` is.
fn gmt8_to_local_time(time) {
    if time == "--:--:--" { return time; }
    let parts = time.split(":");
    if parts.len() != 3 || !two_digits(parts[0], 24) || !two_digits(parts[1], 59) || !two_digits(parts[2], 59) {
        return "Invalid";
    }
    let h = js_parse_int(parts[0]);
    let m = js_parse_int(parts[1]);
    let s = js_parse_int(parts[2]);
    if h == 24 && (m != 0 || s != 0) { return "Invalid"; }
    // 2000-01-01T00:00:00Z, less the 8 hours of the zone
    let ms = 946684800000 + ((h * 60 + m) * 60 + s) * 1000 - 8 * 3600000;
    date_local_iso(ms).sub_string(11, 8)
}

// legacy.fromZigbee.giexWaterValve: the first known datapoint of a message wins
fn fz_water_valve() {
    #{ cluster: "manuSpecificTuya", types: ["commandDataResponse", "commandDataReport"],
       convert: |msg, meta| {
           // giexFzModelConverters: QT06_1 (_TZE200_sh1btabb) reports its times in GMT+8
           let time = |value| if meta.model == "QT06_1" { gmt8_to_local_time(value) } else { value };
           for dp_value in msg.data.dpValues {
               let value = tuya::dp_value(dp_value);
               switch dp_value.dp {
                   2 => return #{ state: if js_truthy(value) { "ON" } else { "OFF" } },
                   1 => return #{ mode: if js_truthy(value) { "capacity" } else { "duration" } },
                   104 => return #{ irrigation_target: value },
                   103 => return #{ cycle_irrigation_num_times: value },
                   105 => return #{ cycle_irrigation_interval: value },
                   111 => return #{ water_consumed: value },
                   101 => return #{ irrigation_start_time: time.call(value) },
                   102 => return #{ irrigation_end_time: time.call(value) },
                   // remove the meaningless ",0" suffix
                   114 => return #{ last_irrigation_duration: value.split(",")[0] },
                   108 => return #{ battery: value },
                   // not a valid temperature reading (misdocumented, usage unclear)
                   106 => return (),
               }
           }
       } }
}

// legacy.toZigbee.giexWaterValve
fn tz_water_valve() {
    #{ key: ["mode", "irrigation_target", "state", "cycle_irrigation_num_times", "cycle_irrigation_interval"],
       convert_set: |key, value, meta| {
           switch key {
               "state" => #{ actions: [tuya::send_dp(giex_dp(key), tuya::DP_BOOL, value == "ON")] },
               "mode" => #{ actions: [tuya::send_dp(giex_dp(key), tuya::DP_BOOL, value == "capacity")], state: #{ mode: value } },
               "irrigation_target" => {
                   // giexTzModelConverters: QT06_2 (_TZE200_a7sghmms) irrigates at least 10 s
                   // (GiEX advice); `sanitized || value`
                   let target = if meta.model == "QT06_2" && value > 0 && value < 10 && meta.state.mode == "duration" { 10 } else { value };
                   #{ actions: [tuya::send_dp(giex_dp(key), tuya::DP_VALUE, target, #{ legacy: true })], state: #{ irrigation_target: target } }
               }
               _ => {
                   let state = #{};
                   state[key] = value;
                   #{ actions: [tuya::send_dp(giex_dp(key), tuya::DP_VALUE, value, #{ legacy: true })], state: state }
               }
           }
       } }
}
