// Converters local to herdsman's src/devices/ctm.ts (`fzLocal`) that several definitions share.
// Scripts use them with `import "local";` as `local::fz_ctm_water_leak_alarm()`.

// fzLocal.ctm_water_leak_alarm: the zone status of a notification (`zonestatus`) or a report
// (`zoneStatus`): bit 0 active water leak, bit 1 water leak, bit 3 battery low
fn fz_ctm_water_leak_alarm() {
    #{ cluster: "ssIasZone", types: ["commandStatusChangeNotification", "attributeReport"],
       convert: |msg, meta| {
           let z = if "zonestatus" in msg.data { msg.data.zonestatus } else { msg.data.zoneStatus ?? 0 };
           #{ active_water_leak: (z & 1) > 0, water_leak: (z & (1 << 1)) > 0, battery_low: (z & (1 << 3)) > 0 }
       } }
}

// --- genOnOff with Datek's attributes ---

const DATEK = 0x1337;

// fzLocal.ctm_mbd_device_enabled (onOff) and ctm_device_enabled (deviceEnabled)
fn fz_device_enabled(attribute) {
    #{ cluster: "genOnOff", types: ["attributeReport", "readResponse"],
       convert: |msg, meta| if msg.data[attribute] != () { #{ device_enabled: on_off(msg.data[attribute]) } } }
}

// fzLocal.ctm_relay_state
fn fz_relay_state() {
    #{ cluster: "genOnOff", types: ["attributeReport", "readResponse"],
       convert: |msg, meta| if msg.data.relayState != () { #{ state: on_off(msg.data.relayState) } } }
}

// tzLocal.ctm_mbd_device_enabled
fn tz_mbd_device_enabled() {
    #{ key: ["device_enabled"],
       convert_set: |key, value, meta| {
           assert_string(value, "device_enabled");
           #{ actions: [zcl::command("genOnOff", value.to_lower(), #{})] }
       },
       convert_get: |key, meta| [zcl::read("genOnOff", ["onOff"])] }
}

// tzLocal.ctm_relay_state
fn tz_relay_state() {
    #{ key: ["state"],
       convert_set: |key, value, meta| #{ actions: [zcl::write("genOnOff", 20481, "bool", get_from_lookup(value, [["OFF", 0], ["ON", 1]]), #{ manufacturer_code: global::DATEK })] },
       convert_get: |key, meta| [zcl::read("genOnOff", ["relayState"], #{ manufacturer_code: global::DATEK })] }
}
