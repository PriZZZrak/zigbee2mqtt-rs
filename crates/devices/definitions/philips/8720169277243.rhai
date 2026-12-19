// Philips 8720169277243 — Hue Secure siren and chime
// Port of the zigbee-herdsman-converters definition (src/devices/philips.ts, "8720169277243").

fn chime_options() { #{ manufacturer_code: 0x100b, disable_default_response: true } }

// fzLocal.siren_is_muted
fn fz_siren_is_muted() {
    #{ cluster: "customHueChime", types: ["attributeReport", "readResponse"],
       convert: |msg, meta| {
           if "sirenIsMuted" in msg.data { #{ state: if js_truthy(msg.data.sirenIsMuted) { "OFF" } else { "ON" } } }
       } }
}

// tzLocal.play_sound: {"sound": .., "volume": 0..100}
fn tz_play_sound() {
    // 6 seems to be the siren, which only its own command starts; 14 to 21 need firmware 1.123.13
    let sounds = [
        ["triple_beep", 1], ["bleep", 2], ["ding_dong_classic", 3], ["ding_dong_modern", 4], ["rise", 5],
        ["westminster_classic", 7], ["westminster_modern", 8], ["ding_dong_xylo", 9], ["hue_default", 10],
        ["sonar", 11], ["swing", 12], ["bright", 13], ["glow", 14], ["bounce", 15], ["reveal", 16],
        ["welcome", 17], ["bright_modern", 18], ["fairy", 19], ["galaxy", 20], ["echo", 21],
    ];
    #{ key: ["play_sound"],
       convert_set: |key, value, meta| {
           assert_object(value);
           if value.sound == () { throw "Expected string or number, got: undefined"; }
           // 0..253; NaN without a volume, which a Buffer holds as 0
           let volume = math_round(if value.volume == () { 0 } else { js_number(value.volume) * 2.53 });
           let payload = buffer::from([0x01, get_from_lookup(value.sound, sounds, 10), 0x00, 0x00, 0x00, volume]);
           if value.sound == "triple_beep" {
               // only its own command plays it, at full volume; the value doesn't seem to matter
               return zcl::command("customHueChime", "playTripleBeep", #{ data: buffer::from_utf8("ffffff") }, chime_options());
           }
           zcl::command("customHueChime", "playSound", #{ data: payload }, chime_options())
       } }
}

// tzLocal.trigger_siren: {"duration": seconds}
fn tz_trigger_siren() {
    #{ key: ["trigger_siren"],
       convert_set: |key, value, meta| {
           assert_object(value);
           let ms = if value.duration == () { 0 } else { math_round(js_number(value.duration) * 1000).to_int() };
           let payload = buffer::from([0x02, 0x06, 0x00, 0x00, 0x00, ms & 0xff, (ms >> 8) & 0xff, (ms >> 16) & 0xff, 0x00]);
           zcl::command("customHueChime", "triggerSiren", #{ data: payload }, chime_options())
       } }
}

// tzLocal.mute_unmute: `state`, OFF is muted; the device reports the change
fn tz_mute_unmute() {
    #{ key: ["state"],
       convert_set: |key, value, meta| {
           if value == "ON" { zcl::command("customHueChime", "unmute", #{}, chime_options()) }
           else if value == "OFF" { zcl::command("customHueChime", "mute", #{}, chime_options()) }
           else { [] }
       },
       convert_get: |key, meta| zcl::read("customHueChime", ["sirenIsMuted"], #{ manufacturer_code: 0x100b }) }
}

device(#{
    zigbee_model: ["COM001"],
    model: "8720169277243",
    vendor: "Philips",
    description: "Hue Secure siren and chime",
    ota: true,

    exposes: [
        e::bare_switch().with_state("state", false, "Mute/unmute siren (off = muted)"),
        e::composite("play_sound", "play_sound", access::SET).with_feature(e::enum_("sound", access::SET, ["bleep", "bounce", "bright", "bright_modern", "ding_dong_classic", "ding_dong_modern", "ding_dong_xylo", "echo", "fairy", "galaxy", "glow", "hue_default", "reveal", "rise", "sonar", "swing", "triple_beep", "welcome", "westminster_classic", "westminster_modern"])).with_feature(e::numeric("volume", access::SET).with_description("Volume 0-100").with_value_min(0).with_value_max(100)),
        e::composite("trigger_siren", "trigger_siren", access::SET).with_feature(e::numeric("duration", access::SET).with_unit("seconds").with_value_min(0).with_value_max(600).with_value_step(1).with_preset("stop", 0, "Stop the siren")),
    ],

    from_zigbee: [
        fz_siren_is_muted(),
    ],
    to_zigbee: [
        tz_play_sound(),
        tz_trigger_siren(),
        tz_mute_unmute(),
    ],

    extend: [
        custom_cluster("customHueChime", 64519, #{ "sirenIsMuted": #{ id: 0, type: 16, write: true }, "soundIDPlaying": #{ id: 1, type: 35, write: true, max: 4294967295 }, "unknownAttr": #{ id: 2, type: 35, write: true, max: 4294967295 } }, #{ manufacturer_code: 4107, commands: #{ "mute": #{ id: 0, parameters: [] }, "unmute": #{ id: 1, parameters: [] }, "triggerSiren": #{ id: 2, parameters: [#{ "name": "data", "type": 1008 }] }, "playSound": #{ id: 3, parameters: [#{ "name": "data", "type": 1008 }] }, "playTripleBeep": #{ id: 4, parameters: [#{ "name": "data", "type": 1008 }] } } }),
        identify(),
    ],

    configure: [
        zcl::bind("customHueChime", #{ endpoint: 11 }),
        zcl::report("customHueChime", [
            #{ attribute: "sirenIsMuted", min: 0, max: 300, change: 0 },
            #{ attribute: "soundIDPlaying", min: 0, max: 300, change: 0 },
            #{ attribute: "unknownAttr", min: 0, max: 300, change: 0 },
        ], #{ endpoint: 11 }),
    ],
});
