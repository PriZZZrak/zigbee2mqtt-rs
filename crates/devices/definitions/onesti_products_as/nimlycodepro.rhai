// Onesti Products AS NimlyCodePRO — Zigbee module for Nimly Code PRO
// Port of the zigbee-herdsman-converters definition (src/devices/onesti.ts, "NimlyCodePRO"):
// fzLocal.nimly_pro_lock_actions, nimly_set_pin_code_response, nimly_clear_pin_code_response,
// tzLocal.easycode_auto_relock and nimly_pincode_lock. The user of the last pin code request is
// kept in the store until the lock answers it.

const SOURCES = ["zigbee", "keypad", "fingerprintsensor", "rfid", "unattributed", "self", "unknown"];

// decodePinCode: ASCII digits (older Connect Modules), packed BCD (newer ones), else hex
fn decode_pin_code(bytes, min_pin_length) {
    let end = bytes.len();
    while end > 0 && bytes[end - 1] == 0 { end -= 1; }
    let data = bytes.extract(0, end);
    if data.is_empty() { return ""; }
    if data.len() >= min_pin_length && data.all(|b| b >= 0x30 && b <= 0x39) {
        return data.reduce(|s, b| s + (b - 0x30).to_string(), "");
    }
    let digits = "";
    for byte in data {
        let high = byte >> 4;
        let low = byte & 0x0f;
        if high > 9 || low > 9 {
            log_debug(`PIN code ${data.len()} bytes long is neither ASCII digits nor BCD, reporting it as hex`);
            return data.to_hex();
        }
        digits += `${high}${low}`;
    }
    digits
}

// the last action of attribute 256: source octet, action octet, 16 bit user
fn lock_action(value) {
    let hex = value.to_hex();
    while hex.len() < 8 { hex = "0" + hex; }
    let source = switch hex.sub_string(0, 2) {
        "00" => "zigbee",
        "02" => "keypad",
        "03" => "fingerprintsensor",
        "04" => "rfid",
        // NimlyCodePRO sends 05 for Zigbee commands, auto relock and the interior keypad alike
        "05" => "unattributed",
        "0a" => "self",
        _ => "unknown",
    };
    let user = parse_int(hex.sub_string(4, 4), 16);
    let result = #{};
    let action = hex.sub_string(2, 2);
    if action == "01" {
        result.last_lock_user = `${user}`;
        result.last_lock_source = source;
        result.action = "lock";
    } else if action == "02" {
        result.last_unlock_user = `${user}`;
        result.last_unlock_source = source;
        result.action = "unlock";
    } else {
        return result;
    }
    result.action_user = user;
    result.action_source_name = source;
    result
}

// nimly_set_pin_code_response / nimly_clear_pin_code_response: the answered user from the store
fn pin_code_response(msg, meta, action) {
    if msg.data.status != 0 {
        store_clear(meta, "nimly_last_pin_user");
        return ();
    }
    let user = store_get(meta, "nimly_last_pin_user");
    let result = #{ action: action };
    if user != () {
        result.action_user = user;
        store_clear(meta, "nimly_last_pin_user");
    }
    result
}

device(#{
    zigbee_model: ["NimlyCodePRO"],
    model: "NimlyCodePRO",
    vendor: "Onesti Products AS",
    description: "Zigbee module for Nimly Code PRO",
    pin_code_count: 50,

    from_zigbee: [
        // nimly_pro_lock_actions
        #{ cluster: "closuresDoorLock", types: ["attributeReport", "readResponse"], convert: |msg, meta| {
            let result = #{};
            let data = msg.data["257"];
            if data != () {
                let reported = msg.data.minPinLen ?? meta.state.min_pin_length;
                let min = if is_number(reported) && reported > 0 { reported } else { 4 };
                result.last_used_pin_code = switch type_of(data) {
                    "array" => decode_pin_code(data, min),
                    "string" => { data.trim(); data }
                    _ => js_string(data),
                };
            }
            if msg.data["256"] != () { result += lock_action(msg.data["256"]); }
            if msg.data.contains("autoRelockTime") { result.auto_relock_time = msg.data.autoRelockTime; }
            if msg.data.numOfPinUsersSupported != () { result.num_pin_users = msg.data.numOfPinUsersSupported; }
            if msg.data.minPinLen != () { result.min_pin_length = msg.data.minPinLen; }
            if msg.data.maxPinLen != () { result.max_pin_length = msg.data.maxPinLen; }
            if result.is_empty() { () } else { result }
        } },
        #{ cluster: "closuresDoorLock", types: ["commandSetPinCodeRsp"],
           convert: |msg, meta| pin_code_response(msg, meta, "pin_code_added") },
        #{ cluster: "closuresDoorLock", types: ["commandClearPinCodeRsp"],
           convert: |msg, meta| pin_code_response(msg, meta, "pin_code_deleted") },
        fz::lock(),
        fz::lock_operation_event(),
        fz::battery(#{ dont_divide_percentage: true }),
        fz::lock_programming_event(),
    ],

    to_zigbee: [
        tz::lock(),
        // easycode_auto_relock
        #{ key: ["auto_relock"], convert_set: |key, value, meta| #{
            actions: [zcl::write("closuresDoorLock", "autoRelockTime", "uint32", if js_truthy(value) { 1 } else { 0 })],
            state: #{ auto_relock: value },
        } },
        tz::lock_auto_relock_time(),
        tz::lock_sound_volume(),
        // nimly_pincode_lock: tz.pincode_lock, the user kept for the lock's answer
        #{ key: ["pin_code"], convert_set: |key, value, meta| {
            store_put(meta, "nimly_last_pin_user", if type_of(value) == "map" { value.user } else { () });
            tz::pincode_lock().convert_set(key, value, meta)
        } },
    ],

    configure: [
        zcl::bind("closuresDoorLock", #{ endpoint: 11 }),
        zcl::bind("genPowerCfg", #{ endpoint: 11 }),
        zcl::report("closuresDoorLock", "lockState", 0, 3600, 0, #{ endpoint: 11 }),
        zcl::report("genPowerCfg", "batteryPercentageRemaining", 3600, 65000, 0, #{ endpoint: 11 }),
        zcl::read("genPowerCfg", ["batteryPercentageRemaining"], #{ endpoint: 11 }),
        zcl::report("genPowerCfg", "batteryVoltage", 3600, 65000, 0, #{ endpoint: 11 }),
        zcl::read("genPowerCfg", ["batteryVoltage"], #{ endpoint: 11 }),
        zcl::read("closuresDoorLock", ["lockState", "soundVolume", "autoRelockTime"], #{ endpoint: 11 }),
        zcl::optional(zcl::read("closuresDoorLock", ["numOfPinUsersSupported", "minPinLen", "maxPinLen"], #{ endpoint: 11 })),
        zcl::set_power_source("Battery"),
    ],

    exposes: [
        e::lock(),
        e::battery(),
        e::sound_volume(),
        e::numeric("voltage", access::STATE).with_unit("mV").with_description("Battery voltage"),
        e::enum_("last_unlock_source", access::STATE, SOURCES).with_description("Last unlock source"),
        e::text("last_unlock_user", access::STATE).with_description("Last unlock user (slot number)"),
        e::enum_("last_lock_source", access::STATE, SOURCES).with_description("Last lock source"),
        e::text("last_lock_user", access::STATE).with_description("Last lock user (slot number)"),
        e::text("last_used_pin_code", access::STATE).with_description("Last used pin code (actual digits)"),
        e::text("action", access::STATE).with_description("Last action"),
        e::numeric("action_user", access::STATE).with_description("User slot that triggered the last action"),
        e::enum_("action_source_name", access::STATE, SOURCES).with_description("Source of the last action"),
        e::binary("auto_relock", access::STATE_SET, true, false).with_description("Auto relock after 7 seconds."),
        e::numeric("auto_relock_time", access::STATE_SET).with_unit("s").with_value_min(0).with_value_max(255)
            .with_description("Auto relock delay in seconds"),
        e::numeric("num_pin_users", access::STATE).with_description("Number of PIN code users supported"),
        e::numeric("min_pin_length", access::STATE).with_description("Minimum PIN code length"),
        e::numeric("max_pin_length", access::STATE).with_description("Maximum PIN code length"),
        e::pincode(),
        e::text("last_successful_pincode_clear", access::STATE).with_description("Last deleted Pincode"),
        e::text("last_successful_pincode_save", access::STATE).with_description("Last saved Pincode"),
    ],
});
