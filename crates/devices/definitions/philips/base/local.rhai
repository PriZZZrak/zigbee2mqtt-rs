// Clusters and converters of src/lib/philips.ts shared by the Hue switches, sensors and the
// Twilight light. Scripts use them with `import "local";`.

const SIGNIFY = 0x100b;
const REPORT = ["attributeReport", "readResponse"];

// philips.m.addManuSpecificPhilipsCluster(): the buttons arrive as `hueNotification`
fn philips_cluster() {
    custom_cluster("manuSpecificPhilips", 0xfc00,
        #{ config: #{ id: 0x0031, type: "bitmap16", write: true } },
        #{ manufacturer_code: global::SIGNIFY, commands_response: #{
            hueNotification: #{ id: 0x00, parameters: [
                #{ name: "button", type: "uint8", max: 0xff },
                #{ name: "unknown1", type: "uint24", max: 0xffffff },
                #{ name: "type", type: "uint8", max: 0xff },
                #{ name: "unknown2", type: "uint8", max: 0xff },
                #{ name: "time", type: "uint8", max: 0xff },
                #{ name: "unknown3", type: "uint8", max: 0xff },
            ] },
        } })
}

// The attributes Philips added to genBasic
fn gen_basic_cluster() {
    custom_cluster("genBasic", 0x0000, #{
        ledIndication: #{ id: 0x0033, type: "boolean", manufacturer_code: global::SIGNIFY, write: true },
        deviceMode: #{ id: 0x0034, type: "enum8", manufacturer_code: global::SIGNIFY, write: true },
    })
}

// .. and to msOccupancySensing
fn occupancy_sensing_cluster() {
    custom_cluster("msOccupancySensing", 0x0406, #{
        motionSensitivity: #{ id: 0x0030, type: "uint8", manufacturer_code: global::SIGNIFY, write: true },
    })
}

// --- buttons ---

// `buttonLookup[msg.data.button]`, `typeLookup[msg.data.type]`; an unknown one is `undefined` in
// herdsman's template string
fn button_name(msg, names) {
    names[msg.data.button.to_string()] ?? "undefined"
}

fn press_type(msg) {
    switch msg.data.type { 0 => "press", 1 => "hold", 2 => "press_release", 3 => "hold_release", _ => "undefined" }
}

// Remembers a press; `#{ action_duration }` in seconds for the types in `timed`
fn press_duration(msg, meta, type, timed) {
    let key = "press_start_" + msg.endpoint;
    if type == "press" {
        store_put(meta, key, date_now());
    } else if type in timed {
        let start = store_get(meta, key);
        // no press seen: Date.now() - undefined is NaN, published as null
        return #{ action_duration: if start == () { () } else { (date_now() - start) / 1000.0 } };
    }
    #{}
}

// The `simulated_brightness` option: the brightness changed by its delta (`up` or down), kept
// within 0..255
fn simulated_brightness(msg, meta, up) {
    let opts = meta.options.simulated_brightness;
    let delta = if type_of(opts) == "map" && opts.delta != () { opts.delta } else { 35 };
    if !up { delta *= -1; }
    let key = "brightness_" + msg.endpoint;
    let brightness = store_get(meta, key, 255) + delta;
    // utils.numberWithinRange(brightness, 0, 255)
    if brightness > 255 { brightness = 255; } else if brightness < 0 { brightness = 0; }
    store_put(meta, key, brightness);
    #{ brightness: brightness, delta: delta }
}

// philips.fz.hue_dimmer_switch
fn fz_hue_dimmer_switch() {
    #{ cluster: "manuSpecificPhilips", types: ["commandHueNotification"],
       options: [e::simulated_brightness()],
       convert: |msg, meta| {
           if already_processed(msg, meta) { return (); }
           let button = button_name(msg, #{ "1": "on", "2": "up", "3": "down", "4": "off" });
           let type = press_type(msg);
           let payload = #{ action: `${button}_${type}` };
           // herdsman compares with "release", which no type is, so only a hold has a duration,
           // and a release changes the brightness too
           payload += press_duration(msg, meta, type, ["hold"]);
           if js_truthy(meta.options.simulated_brightness) && (button == "down" || button == "up") {
               let simulated = simulated_brightness(msg, meta, button == "up");
               payload.brightness = simulated.brightness;
               payload.action_brightness_delta = simulated.delta;
           }
           payload
       } }
}

// philips.fz.hue_wall_switch
fn fz_hue_wall_switch() {
    #{ cluster: "manuSpecificPhilips", types: ["commandHueNotification"],
       convert: |msg, meta| {
           if already_processed(msg, meta) { return (); }
           #{ action: `${button_name(msg, #{ "1": "left", "2": "right" })}_${press_type(msg)}` }
       } }
}

// philips.m.twilightOnOff(): the buttons of the Hue Twilight (philips.fz.hue_twilight)
fn twilight_on_off() {
    extend(#{
        exposes: [e::action([
            "dot_press", "dot_hold", "dot_press_release", "dot_hold_release",
            "hue_press", "hue_hold", "hue_press_release", "hue_hold_release",
        ])],
        from_zigbee: [#{
            cluster: "manuSpecificPhilips", types: ["commandHueNotification"],
            convert: |msg, meta| {
                let type = press_type(msg);
                let payload = #{ action: `${button_name(msg, #{ "1": "dot", "2": "hue" })}_${type}` };
                // only a hold, as for the dimmer switch
                payload += press_duration(msg, meta, type, ["hold"]);
                payload
            },
        }],
        configure: [
            zcl::bind("genOnOff", #{ endpoint: 1 }),
            zcl::bind("manuSpecificPhilips", #{ endpoint: 1 }),
        ],
    })
}

// --- wall switch modules: device mode ---

const DEVICE_MODES = ["single_rocker", "single_push_button", "dual_rocker", "dual_push_button"];

fn e_device_mode() {
    e::enum_("device_mode", access::ALL, global::DEVICE_MODES)
}

// philips.fz.hue_wall_switch_device_mode
fn fz_device_mode() {
    #{ cluster: "genBasic", types: global::REPORT,
       convert: |msg, meta| {
           let mode = msg.data.deviceMode;
           if mode == () { return (); }
           if mode < global::DEVICE_MODES.len() { #{ device_mode: global::DEVICE_MODES[mode] } } else { #{} }
       } }
}

// philips.tz.hue_wall_switch_device_mode: no state, the device reports the new mode
fn tz_device_mode() {
    #{ key: ["device_mode"],
       convert_set: |key, value, meta| {
           assert_string(value);
           validate_value(value, global::DEVICE_MODES);
           zcl::write("genBasic", 0x0034, "enum8", global::DEVICE_MODES.index_of(value), #{ manufacturer_code: global::SIGNIFY })
       },
       convert_get: |key, meta| zcl::read("genBasic", ["deviceMode"], #{ manufacturer_code: global::SIGNIFY }) }
}

// --- motion sensors ---

const SENSITIVITIES = ["low", "medium", "high", "very_high", "max"];

// philips.fz.hue_motion_sensitivity
fn fz_motion_sensitivity() {
    #{ cluster: "msOccupancySensing", types: global::REPORT,
       convert: |msg, meta| {
           let level = msg.data.motionSensitivity;
           if level == () { return (); }
           if level < global::SENSITIVITIES.len() { #{ motion_sensitivity: global::SENSITIVITIES[level] } } else { #{} }
       } }
}

// philips.tz.hue_motion_sensitivity
fn tz_motion_sensitivity() {
    #{ key: ["motion_sensitivity"],
       convert_set: |key, value, meta| {
           let level = get_from_lookup(value, [["low", 0], ["medium", 1], ["high", 2], ["very_high", 3], ["max", 4]]);
           #{ actions: [zcl::write("msOccupancySensing", 0x0030, "uint8", level, #{ manufacturer_code: global::SIGNIFY })],
              state: #{ motion_sensitivity: value } }
       },
       convert_get: |key, meta| zcl::read("msOccupancySensing", ["motionSensitivity"], #{ manufacturer_code: global::SIGNIFY }) }
}

// philips.fz.hue_motion_led_indication
fn fz_led_indication() {
    #{ cluster: "genBasic", types: global::REPORT,
       convert: |msg, meta| {
           let led = msg.data.ledIndication;
           if led == () { return (); }
           // `=== true`: herdsman reads the boolean as a number
           #{ led_indication: led == true }
       } }
}

// philips.tz.hue_motion_led_indication
fn tz_led_indication() {
    #{ key: ["led_indication"],
       convert_set: |key, value, meta| #{
           actions: [zcl::write("genBasic", 0x0033, "boolean", value, #{ manufacturer_code: global::SIGNIFY })],
           state: #{ led_indication: value },
       },
       convert_get: |key, meta| zcl::read("genBasic", ["ledIndication"], #{ manufacturer_code: global::SIGNIFY }) }
}
