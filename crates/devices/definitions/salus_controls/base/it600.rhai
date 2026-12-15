// Salus iT600 (salusExtend, fzLocal.it600_status and the it600 tzLocal converters of herdsman's
// src/devices/salus_controls.ts): the gateway's genBasic, the manuSpecificSalusIt600 cluster,
// the time sync the devices need to stay on the network, and the thermostats' converters.
// Scripts use them with `import "it600";`.
// iT600 protocol: https://github.com/mikkelke/salus-zigbee/blob/main/PROTOCOL.md

// salusExtend.addGatewayBasic: what the devices read of the coordinator's genBasic
fn gateway_basic() {
    custom_cluster("genBasic", 0x0000, #{
        manufacturerName: #{ id: 0x0004, type: "char_str", "default": "Computime", max_len: 32 },
        modelId: #{ id: 0x0005, type: "char_str", "default": "SAU2AG1", max_len: 32 },
    })
}

// salusExtend.addIt600Cluster: the wiring centre sends client to server, the thermostat server
// to client
fn cluster() {
    let payload = [#{ name: "payload", type: "buffer" }];
    custom_cluster("manuSpecificSalusIt600", 0xfc00, #{}, #{
        manufacturer_code: 4216, // COMPUTIME
        commands: #{ syncRequest: #{ id: 0x10, parameters: payload } },
        commands_response: #{
            syncRequest: #{ id: 0x10, parameters: payload },
            record: #{ id: 0x31, parameters: payload },
            write: #{ id: 0x32, parameters: payload },
            syncResponse: #{ id: 0x81, parameters: payload },
        },
    })
}

// The answer to a sync request: the local time in seconds since 2000
fn sync_response(device_number, endpoint) {
    let payload = buffer::alloc(15);
    payload[0] = device_number;
    payload.write_uint32_le(math_round((date_now() - 946684800000) / 1000.0 - timezone_offset() * 60), 2);
    payload[6] = 0x02; // 24-hour clock, no DST
    payload[7] = 13; // UTC time zone, the time is local already
    for i in 9..13 {
        payload[i] = 0xff;
    }
    payload[13] = 0x31;
    zcl::command_response("manuSpecificSalusIt600", "syncResponse", #{ payload: payload }, #{ endpoint: endpoint })
}

// salusExtend.it600Sync: the device leaves the network when its sync request is not answered
fn time_sync(device_number, endpoint_id) {
    extend(#{
        responders: [#{
            cluster: "manuSpecificSalusIt600",
            types: ["commandSyncRequest"],
            respond: |msg, meta| sync_response(device_number, msg.endpoint),
        }],
        on_event: [#{ events: ["deviceAnnounce", "deviceInterview:successful"], actions: |event, meta| {
            if meta.device.get_endpoint(endpoint_id) != () {
                sync_response(device_number, endpoint_id)
            }
        } }],
    })
}

// it600Write: `[handle, ...command, ...args]`; handles 1-127 (a counter of all devices), the
// device uses the others for its own reports
fn write(command, args) {
    let handle = (store_get("salusIt600", "it600Handle", 0) % 0x7f) + 1;
    store_put("salusIt600", "it600Handle", handle);
    let payload = buffer::from([handle] + buffer::from_utf8(command) + args);
    zcl::command_response("manuSpecificSalusIt600", "write", #{ payload: payload })
}

// fzLocal.it600_status
fn fz_status() {
    #{
        cluster: "manuSpecificSalusIt600",
        types: ["commandRecord"],
        convert: |msg, meta| {
            let record = msg.data.payload;
            if record.byte(0) != 0x71 {
                return ();
            }
            // the decimal digits of the bytes' hex (`Number(record.subarray(..).toString("hex"))`)
            let bcd = |offset, length| js_number(record.extract(offset, length).to_hex());
            let result = #{
                current_heating_setpoint: bcd.call(9, 2) / 100,
                system_mode: if record.byte(3) == 7 { "off" } else if record.byte(15) == 3 { "cool" } else { "heat" },
                running_state: if record.byte(17) == 1 { "heat" } else { "idle" },
                child_lock: if record.byte(23) == 1 { "LOCK" } else { "UNLOCK" },
                humidity: bcd.call(24, 1),
            };
            if meta.model != "SQ610NH" && record.len() > 49 && record[49] < 6 {
                result.battery = [0, 10, 25, 50, 75, 100][record[49]];
            }
            // 12.34 is a placeholder the thermostat regularly sends instead of a reading
            if record.read_uint16_be(4) != 0x1234 {
                result.local_temperature = bcd.call(4, 2) / 100;
            }
            result
        },
    }
}

// tzLocal.it600_system_mode
fn tz_system_mode() {
    #{ key: ["system_mode"],
       convert_set: |key, value, meta| {
           let actions = if value == "off" {
               [write("B20", [7])] // Standby
           } else {
               [write("B20", [2]), write("B48", [if value == "cool" { 3 } else { 4 }])] // Permanent hold
           };
           #{ actions: actions, state: #{ system_mode: value } }
       } }
}

// tzLocal.it600_setpoint: the cooling setpoint in cool mode
fn tz_setpoint() {
    #{ key: ["current_heating_setpoint"],
       convert_set: |key, value, meta| {
           assert_number(value, key);
           let mode = meta.message.system_mode;
           if mode == () {
               mode = meta.state.system_mode;
           }
           let half_degrees = math_round(value * 2.0).to_int();
           #{
               actions: [write(if mode == "cool" { "B33" } else { "B34" }, [half_degrees + 0x20])],
               state: #{ current_heating_setpoint: half_degrees / 2.0 },
           }
       } }
}

// tzLocal.it600_child_lock
fn tz_child_lock() {
    #{ key: ["child_lock"],
       convert_set: |key, value, meta| {
           let args = [0, 0, if value == "LOCK" { 0x41 } else { 0x42 }];
           args.pad(13, 0);
           #{ actions: [write("B03", args)], state: #{ child_lock: value } }
       } }
}

// tzLocal.it600_wiring_centre_zones: needs the wiring centre's network address (KL08RF keeps it
// at start)
fn tz_wiring_centre_zones() {
    #{ key: ["wiring_centre_zones"],
       convert_set: |key, value, meta| {
           assert_array(value, key);
           let wiring_centre = store_get("salusIt600", "wiringCentre");
           if wiring_centre == () {
               throw "Wiring centre (KL08RF) has to join first";
           }
           let args = buffer::alloc(33);
           args[1] = 0x11; // Wiring centre number 1
           args[2] = 0x01;
           args.write_uint16_le(wiring_centre, 4);
           args[6] = 0xfe; // Pair request
           args[7] = 0x01; // Take over zones held by another thermostat
           for zone in value {
               // `args[7 + Number(zone)] = 0x01`: a Buffer ignores other indexes
               let i = 7 + js_number(zone);
               if i == i.floor() && i >= 0 && i < 33 {
                   args[i.to_int()] = 0x01;
               }
           }
           write("B47", args)
       } }
}

// The thermostats' exposes (SQ610RFNH also has the battery)
fn thermostat_exposes(battery) {
    let exposes = [
        e::climate()
            .with_setpoint("current_heating_setpoint", 5, 40, 0.5, access::STATE_SET)
            .with_local_temperature(access::STATE)
            .with_system_mode(["off", "heat", "cool"], access::STATE_SET)
            .with_running_state(["idle", "heat"], access::STATE),
        e::humidity(),
    ];
    if battery {
        exposes.push(e::battery());
    }
    exposes + [
        e::child_lock(),
        e::list("wiring_centre_zones", access::SET, e::numeric("zone", access::SET).with_value_min(1).with_value_max(8))
            .with_description("Pairs the thermostat with these wiring centre zones, taking them over from any other thermostat"),
    ]
}
