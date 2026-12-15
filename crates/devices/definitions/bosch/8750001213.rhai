// Bosch 8750001213 — Twinguard
// Port of the zigbee-herdsman-converters definition (src/devices/bosch.ts, "8750001213",
// `boschExtend.twinguard`).
//
// A fire or pre-alarm the device raises (genAlarms `alarm` 0x10 / 0x11) is acknowledged with
// the same alarm sent back (`commandResponse`), a responder here. `sensitivity`, `pre_alarm`
// and `heartbeat` are published as herdsman does, `Object.keys(lookup)[value]`: the key at the
// value's position, not the key of the value.

const MANUFACTURER = #{ manufacturer_code: 0x1209, send_policy: "immediate" };

fn options_on(endpoint) {
    let o = global::MANUFACTURER;
    o.endpoint = endpoint;
    o
}

fn sensitivity_lookup() { #{ low: 0x03, medium: 0x02, high: 0x01 } }
fn siren_lookup() { #{ stop: 0x00, pre_alarm: 0x01, fire: 0x02, burglar: 0x03 } }
fn off_on_lookup() { #{ OFF: 0x00, ON: 0x01 } }

// `Object.keys(lookup)[index]` (undefined beyond the keys)
fn key_at(keys, index) {
    if index >= 0 && index < keys.len() { keys[index] } else { () }
}

fn alarm(code) {
    zcl::command_response("genAlarms", "alarm", #{ alarmcode: code, clusterid: 0xe000 })
}

fn twinguard_set(key, value, meta) {
    let options = global::MANUFACTURER;
    let on_12 = options;
    on_12.endpoint = 12;
    switch key {
        "sensitivity" => {
            let index = get_from_lookup(value, sensitivity_lookup());
            #{ actions: [zcl::write("twinguardSmokeDetector", "sensitivity", "uint16", index, options)], state: #{ sensitivity: value } }
        }
        "pre_alarm" => {
            let index = get_from_lookup(value, off_on_lookup());
            #{ actions: [zcl::write("twinguardOptions", "pre_alarm", "bitmap8", index, options)], state: #{ pre_alarm: value } }
        }
        "heartbeat" => {
            let index = get_from_lookup(value, off_on_lookup());
            #{ actions: [zcl::write("twinguardSetup", "heartbeat", "bitmap8", index, on_12)], state: #{ heartbeat: value } }
        }
        "self_test" => {
            if js_truthy(value) { [zcl::command("twinguardSmokeDetector", "initiateTestMode", #{}, options)] } else { [] }
        }
        "alarm" => {
            switch get_from_lookup(value, siren_lookup()) {
                0 => [alarm(0x16), alarm(0x14), zcl::command("twinguardAlarm", "burglarAlarm", #{ data: 0 }, on_12)],
                1 => #{ actions: [alarm(0x11)], state: #{ siren_state: "pre_alarm" } },
                2 => #{ actions: [alarm(0x10)], state: #{ siren_state: "fire" } },
                3 => [zcl::command("twinguardAlarm", "burglarAlarm", #{ data: 1 }, on_12)],
            }
        }
    }
}

fn twinguard_get(key, meta) {
    let options = global::MANUFACTURER;
    let on_12 = options;
    on_12.endpoint = 12;
    switch key {
        "sensitivity" => [zcl::read("twinguardSmokeDetector", ["sensitivity"], options)],
        "pre_alarm" => [zcl::read("twinguardOptions", ["pre_alarm"], options)],
        "heartbeat" => [zcl::read("twinguardSetup", ["heartbeat"], on_12)],
        "alarm" | "self_test" => [zcl::read("twinguardAlarm", ["alarm_status"], on_12)],
        _ => { throw `Unhandled key boschExtend.twinguard.toZigbee.convertGet ${key}`; }
    }
}

fn measurements(msg) {
    let result = #{};
    let data = msg.data;
    if data.humidity != () {
        let humidity = to_number(data.humidity) / 100.0;
        if humidity >= 0 && humidity <= 100 {
            result.humidity = humidity;
        }
    }
    if data.airpurity != () {
        let iaq = to_number(data.airpurity);
        result.aqi = iaq;
        result.eco2 = iaq * 10 + 500;
    }
    if data.temperature != () {
        result.temperature = to_number(data.temperature) / 100.0;
    }
    if data.illuminance != () {
        result.illuminance = precision_round(data.illuminance / 2.0, 2);
    }
    if data.battery != () {
        result.battery = precision_round(data.battery / 2.0, 2);
    }
    result
}

fn alarm_status(msg) {
    let result = #{};
    let status = msg.data.alarm_status;
    if status != () {
        result.self_test = (status & (1 << 24)) > 0;
        result.smoke = (status & (1 << 7)) > 0;
        result.siren_state = switch status {
            2097184 => "clear",
            18874400 => "self_test",
            35651616 => "burglar",
            2097282 => "pre_alarm",
            2097281 => "fire",
            2097216 => "silenced",
            _ => (),
        };
    }
    result
}

device(#{
    zigbee_model: ["Champion"],
    model: "8750001213",
    vendor: "Bosch",
    description: "Twinguard",

    extend: [
        custom_cluster("twinguardSmokeDetector", 0xe000, #{
            "sensitivity": #{ id: 0x4003, type: "uint16", write: true, max: 0xffff },
        }, #{
            manufacturer_code: 0x1209,
            commands: #{ "initiateTestMode": #{ id: 0x00, parameters: [] } },
        }),
        custom_cluster("twinguardMeasurements", 0xe002, #{
            "humidity": #{ id: 0x4000, type: "uint16", write: true, max: 0xffff },
            "unknown1": #{ id: 0x4001, type: "uint16", write: true, max: 0xffff },
            "unknown2": #{ id: 0x4002, type: "uint16", write: true, max: 0xffff },
            "airpurity": #{ id: 0x4003, type: "uint16", write: true, max: 0xffff },
            "temperature": #{ id: 0x4004, type: "int16", write: true, min: -32768 },
            "illuminance": #{ id: 0x4005, type: "uint16", write: true, max: 0xffff },
            "battery": #{ id: 0x4006, type: "uint16", write: true, max: 0xffff },
            "unknown3": #{ id: 0x4007, type: "uint16", write: true, max: 0xffff },
            "unknown4": #{ id: 0x4008, type: "uint16", write: true, max: 0xffff },
            "pressure": #{ id: 0x4009, type: "uint16", write: true, max: 0xffff },
            "unknown6": #{ id: 0x400a, type: "uint16", write: true, max: 0xffff },
            "unknown7": #{ id: 0x400b, type: "uint16", write: true, max: 0xffff },
            "unknown8": #{ id: 0x400c, type: "uint16", write: true, max: 0xffff },
        }, #{ manufacturer_code: 0x1209 }),
        custom_cluster("twinguardOptions", 0xe004, #{
            "unknown1": #{ id: 0x4000, type: "bitmap8", write: true },
            "pre_alarm": #{ id: 0x4001, type: "bitmap8", write: true },
        }, #{ manufacturer_code: 0x1209 }),
        custom_cluster("twinguardSetup", 0xe006, #{
            "unknown1": #{ id: 0x5003, type: "int8", write: true, min: -128 },
            "unknown2": #{ id: 0x5004, type: "uint8", write: true, max: 0xff },
            "heartbeat": #{ id: 0x5005, type: "bitmap8", write: true },
        }, #{
            manufacturer_code: 0x1209,
            commands: #{ "pairingCompleted": #{ id: 0x01, parameters: [] } },
        }),
        custom_cluster("twinguardAlarm", 0xe007, #{
            "alarm_status": #{ id: 0x5000, type: "bitmap32", write: true },
        }, #{
            manufacturer_code: 0x1209,
            commands: #{ "burglarAlarm": #{ id: 0x01, parameters: [#{ name: "data", type: "uint8", max: 0xff }] } },
        }),
    ],

    exposes: [
        e::binary("smoke", access::STATE, true, false).with_description("Indicates whether the device detected smoke"),
        e::numeric("temperature", access::STATE).with_value_min(0).with_value_max(65).with_value_step(0.1).with_unit("°C").with_description("Temperature"),
        e::numeric("humidity", access::STATE).with_value_min(0).with_value_max(100).with_value_step(0.1).with_unit("%").with_description("Relative humidity"),
        e::numeric("eco2", access::STATE).with_value_min(500).with_value_max(5500).with_value_step(1).with_label("eCO₂").with_unit("ppm").with_description("TVOC-derived CO₂-equivalent"),
        e::numeric("aqi", access::STATE).with_value_min(0).with_value_max(500).with_value_step(1).with_label("IAQ").with_description("Index for Air Quality"),
        e::illuminance(),
        e::numeric("battery", access::STATE).with_unit("%").with_value_min(0).with_value_max(100).with_description("Remaining battery in %").with_category("diagnostic"),
        e::text("siren_state", access::STATE).with_description("Siren state").with_category("diagnostic"),
        e::enum_("alarm", access::ALL, ["stop", "pre_alarm", "fire", "burglar"]).with_description("Alarm mode for siren"),
        e::binary("self_test", access::ALL, true, false).with_description("Initiate self-test").with_category("config"),
        e::enum_("sensitivity", access::ALL, ["low", "medium", "high"]).with_description("Sensitivity of the smoke detector").with_category("config"),
        e::binary("pre_alarm", access::ALL, "ON", "OFF").with_description("Enable/disable pre-alarm").with_category("config"),
        e::binary("heartbeat", access::ALL, "ON", "OFF").with_description("Enable/disable heartbeat (blue LED)").with_category("config"),
    ],

    from_zigbee: [
        #{
            cluster: "twinguardSmokeDetector",
            types: ["attributeReport", "readResponse"],
            convert: |msg, meta| {
                let result = #{};
                if msg.data.sensitivity != () {
                    result.sensitivity = key_at(["low", "medium", "high"], msg.data.sensitivity);
                }
                result
            },
        },
        #{ cluster: "twinguardMeasurements", types: ["attributeReport", "readResponse"], convert: |msg, meta| measurements(msg) },
        #{
            cluster: "twinguardOptions",
            types: ["attributeReport", "readResponse"],
            convert: |msg, meta| {
                let result = #{};
                if msg.data.pre_alarm != () {
                    result.pre_alarm = key_at(["OFF", "ON"], msg.data.pre_alarm);
                }
                result
            },
        },
        #{
            cluster: "twinguardSetup",
            types: ["attributeReport", "readResponse"],
            convert: |msg, meta| {
                let result = #{};
                if msg.data.heartbeat != () {
                    result.heartbeat = key_at(["OFF", "ON"], msg.data.heartbeat);
                }
                result
            },
        },
        #{ cluster: "twinguardAlarm", types: ["attributeReport", "readResponse"], convert: |msg, meta| alarm_status(msg) },
        #{
            cluster: "genAlarms",
            types: ["commandAlarm", "readResponse"],
            convert: |msg, meta| {
                if "alarmcode" in msg.data {
                    let state = switch msg.data.alarmcode {
                        16 => "fire",
                        17 => "pre_alarm",
                        20 => "clear",
                        22 => "silenced",
                        _ => (),
                    };
                    return #{ siren_state: state };
                }
            },
        },
    ],

    responders: [#{
        cluster: "genAlarms",
        types: ["commandAlarm", "readResponse"],
        respond: |msg, meta| {
            let code = msg.data.alarmcode;
            if code == 0x10 || code == 0x11 {
                [zcl::command_response("genAlarms", "alarm", #{ alarmcode: code, clusterid: 0xe000 }, #{ endpoint: msg.endpoint })]
            } else {
                []
            }
        },
    }],

    to_zigbee: [#{
        key: ["sensitivity", "pre_alarm", "self_test", "alarm", "heartbeat"],
        convert_set: |key, value, meta| twinguard_set(key, value, meta),
        convert_get: |key, meta| twinguard_get(key, meta),
    }],

    configure: [
        zcl::bind("genPollCtrl", #{ endpoint: 7 }),
        zcl::bind("genAlarms", #{ endpoint: 1 }),
        zcl::bind("twinguardSmokeDetector", #{ endpoint: 1 }),
        zcl::bind("twinguardOptions", #{ endpoint: 1 }),
        zcl::bind("twinguardMeasurements", #{ endpoint: 3 }),
        zcl::bind("twinguardSetup", #{ endpoint: 12 }),
        zcl::bind("twinguardAlarm", #{ endpoint: 12 }),
        // needed for pairing
        zcl::read("twinguardOptions", ["unknown1"], options_on(1)),
        zcl::command("twinguardSetup", "pairingCompleted", #{}, options_on(12)),
        // setting defaults
        zcl::write("twinguardSmokeDetector", "sensitivity", "uint16", 0x0002, options_on(1)),
        zcl::write("twinguardOptions", "pre_alarm", "bitmap8", 0x01, options_on(1)),
        zcl::write("twinguardSetup", "heartbeat", "bitmap8", 0x01, options_on(12)),
        zcl::read("twinguardSmokeDetector", ["sensitivity"], options_on(1)),
        zcl::read("twinguardOptions", ["pre_alarm"], options_on(1)),
        zcl::read("twinguardSetup", ["heartbeat"], options_on(12)),
    ],
});
