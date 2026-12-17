// Ensystec Ensystec-Leak-Protect-Zigbee — Leak protect controller with Zigbee module
// Port of the zigbee-herdsman-converters definition (src/devices/ensystec.ts), with its local
// extends elpcResetAlarm, elpcForceOpen and elpcCurrentSummDelivered. Endpoints 7..16 are the
// wired inputs, 17..26 the wireless channels.

// elpcResetAlarm: EnsystecLeakProtect command 0x00
fn reset_alarm() {
    extend(#{
        exposes: [e::enum_("alarm_reset", access::SET, ["reset"]).with_description("Reset alarm")],
        to_zigbee: [#{
            key: ["alarm_reset"],
            convert_set: |key, value, meta| {
                assert_string(value, key);
                if value != "reset" { throw `'${value}' not allowed, choose between: reset`; }
                let state = #{};
                state[key] = value;
                #{ actions: [zcl::command("EnsystecLeakProtect", 0x00, [])], state: state }
            },
        }],
    })
}

// elpcForceOpen({endpointName}): genOnOff `on` (0x01) to the endpoint
fn force_open(endpoint_name) {
    let id = parse_int(endpoint_name);
    extend(#{
        exposes: [e::enum_("force_open", access::SET, ["Force open"]).with_description("Force open electric valves")
            .with_endpoint(endpoint_name)],
        to_zigbee: [#{
            key: ["force_open"],
            convert_set: |key, value, meta| [zcl::command("genOnOff", 0x01, [], #{ endpoint: id })],
        }],
    })
}

// the position of the endpoint the message came from in `endpoints`, () when none
fn endpoint_index(endpoints, msg) {
    let i = endpoints.index_of(msg.endpoint_name);
    if i < 0 || i >= 10 { () } else { i }
}

// the meter's divisor or multiplier kept per endpoint (herdsman's globalStore of the endpoint)
fn scale_key(name, endpoint) {
    `${name}_${endpoint}`
}

// a /set of the meter's divisor or multiplier: write, keep it, read the meter
fn scale_set(names, attribute, store_name) {
    #{
        key: names,
        convert_get: |key, meta| [zcl::read("seMetering", [attribute])],
        convert_set: |key, value, meta| {
            assert_number(value);
            let v = math_round(value);
            let write = [];
            write.push([attribute, v]);
            store_put(meta, scale_key(store_name, meta.endpoint_name ?? "1"), v);
            let state = #{};
            state[key] = value;
            // readAfterWriteTime: 250 reads the converter's own attribute back
            #{ actions: [zcl::write("seMetering", write), zcl::read("seMetering", ["currentSummDelivered"]),
                zcl::delayed(250, zcl::read("seMetering", [attribute]))], state: state }
        },
    }
}

// a seMetering attribute published under the name of its endpoint's input
fn scale_from(endpoints, names, attribute, store_name) {
    #{
        cluster: "seMetering",
        types: ["attributeReport", "readResponse"],
        convert: |msg, meta| {
            let result = #{};
            let value = msg.data[attribute];
            if value == () { return result; }
            let i = endpoint_index(endpoints, msg);
            if i != () { result[postfix_with_endpoint_name(names[i], msg, meta)] = value; }
            store_put(meta, scale_key(store_name, msg.endpoint), value);
            result
        },
    }
}

// elpcCurrentSummDelivered({endpointNames}): a water meter per input, scaled by the divisor and
// multiplier last seen of its endpoint
fn current_summ_delivered(endpoints) {
    let energy = [];
    let divisor = [];
    let multiplier = [];
    for n in 1..=10 {
        energy.push(`input_${n}_water_meter`);
        divisor.push(`input_${n}_divisor`);
        multiplier.push(`input_${n}_multiplier`);
    }
    let exposes = [];
    for i in 0..endpoints.len() {
        let ep = endpoints[i];
        exposes += [
            e::numeric(energy[i], access::ALL).with_description(`Water meter on input ${i + 1}`).with_endpoint(ep)
                .with_unit("m3").with_value_min(0).with_value_max(281474976710655),
            e::numeric(divisor[i], access::ALL).with_description(`Divisor of water meter ${i + 1}`).with_endpoint(ep)
                .with_value_min(1).with_value_max(16777215),
            e::numeric(multiplier[i], access::ALL).with_description(`Multiplier of water meter ${i + 1}`).with_endpoint(ep)
                .with_value_min(1).with_value_max(16777215),
        ];
    }
    [
        extend(#{
            exposes: exposes,
            configure: [
                zcl::setup_reading("seMetering", ["multiplier", "divisor", "currentSummDelivered"], #{ endpoint_names: endpoints }),
            ],
        }),
        bind_cluster(#{ cluster: "seMetering", cluster_type: "input", endpoint_names: endpoints }),
        extend(#{
            configure: [zcl::setup_reporting(#{ cluster: "seMetering", attribute: "currentSummDelivered",
                config: #{ min: 5, max: 3600, change: 1 }, access: "GET", endpoint_names: endpoints })],
            to_zigbee: [
                scale_set(divisor, "divisor", "Divisor"),
                scale_set(multiplier, "multiplier", "Multiplier"),
                #{
                    key: energy,
                    convert_get: |key, meta| [zcl::read("seMetering", ["currentSummDelivered"])],
                    convert_set: |key, value, meta| {
                        assert_number(value);
                        [zcl::write("seMetering", [["currentSummDelivered", math_round(value)]])]
                    },
                },
            ],
            from_zigbee: [
                scale_from(endpoints, divisor, "divisor", "Divisor"),
                scale_from(endpoints, multiplier, "multiplier", "Multiplier"),
                #{
                    cluster: "seMetering",
                    types: ["attributeReport", "readResponse"],
                    convert: |msg, meta| {
                        let result = #{};
                        let value = msg.data.currentSummDelivered;
                        if value == () { return result; }
                        let d = store_get(meta, scale_key("Divisor", msg.endpoint)) ?? 1;
                        let m = store_get(meta, scale_key("Multiplier", msg.endpoint)) ?? 1;
                        let i = endpoint_index(endpoints, msg);
                        if i != () {
                            result[postfix_with_endpoint_name(energy[i], msg, meta)] = (value.to_float() * m) / d;
                        }
                        result
                    },
                },
            ],
        }),
    ]
}

fn leak_binary(name, endpoint, attribute, value_on, value_off, reporting, description) {
    let args = #{ name: name, endpoint_name: endpoint, cluster: "EnsystecLeakProtect", attribute: attribute,
        value_on: value_on, value_off: value_off, access: "STATE_GET", description: description };
    if reporting { args.reporting = #{ min: 0, max: 65000, change: 0 }; }
    binary(args)
}

let endpoints = [];
for id in 1..=26 { endpoints.push([`${id}`, id]); }

let inputs = [];
let channels = [];
for n in 1..=10 {
    let input = `${n + 6}`;
    inputs.push(enum_lookup(#{ name: `input_${n}_config`, endpoint_name: input, cluster: "EnsystecLeakProtect",
        attribute: "inputConfig", lookup: [["deactivated", 0], ["sensor", 1], ["meter", 2]], reporting: false,
        description: `Input ${n} configuration` }));
}
for n in 1..=10 {
    inputs.push(leak_binary(`input_${n}_leak_detect`, `${n + 6}`, "leakDetect", ["Leak", 1], ["Dry", 0], true,
        `Leak detection on input ${n}`));
}
for n in 1..=10 {
    inputs.push(leak_binary(`input_${n}_wire_break_control`, `${n + 6}`, "onLine", ["online", 1], ["offline", 0], true,
        `Wire break control on input ${n}`));
}
for n in 1..=10 {
    channels.push(leak_binary(`channel_${n}_connection_control`, `${n + 16}`, "onLine", ["online", 1], ["offline", 0], false,
        `Connection control on wireless channel ${n}`));
}
for n in 1..=10 {
    channels.push(leak_binary(`channel_${n}_leak_detect`, `${n + 16}`, "leakDetect", ["Leak", 1], ["Dry", 0], true,
        `Leak detection on wireless channel ${n}`));
}
for n in 1..=10 {
    channels.push(leak_binary(`channel_${n}_battery_low`, `${n + 16}`, "batteryLow", ["Low", 1], ["Normal", 0], true,
        `Battery level of wireless sensor on channel ${n}`));
}

device(#{
    zigbee_model: ["Ensystec.ELPC"],
    model: "Ensystec-Leak-Protect-Zigbee",
    vendor: "Ensystec",
    description: "Leak protect controller with Zigbee module",
    ota: true,

    extend: [
        device_endpoints(#{ endpoints: endpoints }),
        custom_cluster("EnsystecLeakProtect", 0x6604, #{
            onLine: #{ id: 0x6601, type: "bool", max: 255 },
            leakDetect: #{ id: 0x6602, type: "bool", max: 255 },
            inputConfig: #{ id: 0x6607, type: "uint8", write: true, max: 255 },
            batteryLow: #{ id: 0x6612, type: "bool", max: 255 },
        }, #{ manufacturer_code: 0x6666, commands: #{ resetAlarm: #{ id: 0x00, parameters: [] } } }),
        custom_cluster("genOnOff", 6, #{
            positionPercent: #{ id: 0x6600, type: "uint8", manufacturer_code: 0x6666, max: 255 },
            electricValveConnection: #{ id: 0x6601, type: "bool", manufacturer_code: 0x6666, max: 255 },
        }),
        custom_cluster("seMetering", 0x0702, #{
            currentSummDelivered: #{ id: 0x0000, type: "uint48", write: true, max: 281474976710655 },
            multiplier: #{ id: 0x0301, type: "uint24", write: true, max: 16777215 },
            divisor: #{ id: 0x0302, type: "uint24", write: true, max: 16777215 },
        }),
        on_off(#{ power_on_behavior: false, endpoint_names: ["1"], description: "Power on/off" }),
        ias_zone_alarm(#{ zone_type: "water_leak", zone_attributes: ["alarm_1"] }),
        binary(#{ name: "battery_low", endpoint_name: "1", cluster: "EnsystecLeakProtect", attribute: "batteryLow",
            value_on: ["Low", 1], value_off: ["Normal", 0], reporting: #{ min: 0, max: 65000, change: 0 },
            description: "Low battery", access: "STATE_GET" }),
        enum_lookup(#{ name: "power", lookup: [["unknown", 0], ["mains (single phase)", 1], ["mains (3 phase)", 2], ["battery", 3]],
            cluster: "genBasic", attribute: "powerSource", access: "STATE_GET",
            reporting: #{ min: 0, max: 65000, change: 0 }, description: "Power indicator" }),
        reset_alarm(),
        force_open("6"),
    ] + current_summ_delivered(["7", "8", "9", "10", "11", "12", "13", "14", "15", "16"]) + [
        on_off(#{ power_on_behavior: false, endpoint_names: ["2"], description: "Open/close control of electric valve(-s) on OUT1" }),
        numeric(#{ name: "position_percent", endpoint_names: ["2"], access: "STATE_GET", unit: "%", cluster: "genOnOff",
            attribute: "positionPercent", description: "Electric valve(-s) position on OUT1" }),
        binary(#{ name: "electric_valve_connection_out1", cluster: "genOnOff", endpoint_name: "2",
            attribute: "electricValveConnection", access: "STATE_GET", value_on: ["Connected", 1],
            value_off: ["Not connected", 0], description: "Electric valve(-s) connected to OUT1" }),
        on_off(#{ power_on_behavior: false, endpoint_names: ["3"], description: "Open/close control of electric valves on OUT2" }),
        numeric(#{ name: "position_percent", access: "STATE_GET", endpoint_names: ["3"], unit: "%", cluster: "genOnOff",
            attribute: "positionPercent", description: "Electric valve(-s) position on OUT2" }),
        binary(#{ name: "electric_valve_connection_out2", cluster: "genOnOff", endpoint_name: "3",
            attribute: "electricValveConnection", access: "STATE_GET", value_on: ["Connected", 1],
            value_off: ["Not connected", 0], description: "Electric valve(-s) connected to OUT2" }),
    ] + inputs + channels,
});
