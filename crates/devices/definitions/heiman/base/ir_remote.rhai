// The IR remotes of herdsman's src/devices/heiman.ts (HS1IRC, HS2IRC): the custom cluster
// `heimanSpecificInfraRedRemote` (src/lib/heiman.ts,
// `addCustomClusterHeimanSpecificInfraRedRemote`) and the local converters
// `heiman_ir_remote`. Scripts use them with `import "ir_remote";`.

fn custom_cluster() {
    let u8 = |name| #{ name: name, type: "uint8", max: 0xff };
    custom_cluster("heimanSpecificInfraRedRemote", 0xfc82, #{}, #{
        manufacturer_code: 0x120b,
        commands: #{
            "sendKey": #{ id: 0xf0, parameters: [u8.call("id"), u8.call("keyCode")] },
            // Total we can have 30 keycode for each device ID (1..30).
            "studyKey": #{ id: 0xf1, parameters: [u8.call("id"), u8.call("keyCode")] },
            "deleteKey": #{ id: 0xf3, parameters: [u8.call("id"), u8.call("keyCode")] },
            // Total we can have 15 device IDs (1..15).
            "createId": #{ id: 0xf4, parameters: [u8.call("modelType")] },
            "getIdAndKeyCodeList": #{ id: 0xf6, parameters: [] },
        },
        commands_response: #{
            "studyKeyRsp": #{ id: 0xf2, parameters: [u8.call("id"), u8.call("keyCode"), u8.call("result")] },
            "createIdRsp": #{ id: 0xf5, parameters: [u8.call("id"), u8.call("modelType")] },
            "getIdAndKeyCodeListRsp": #{ id: 0xf7, parameters: [
                u8.call("packetsTotal"),
                u8.call("packetNumber"),
                u8.call("packetLength"),
                // BuffaloZclDataType.LIST_UINT8: { ID, ModeType, KeyNum, KeyCode[KeyNum] }...
                #{ name: "learnedDevicesList", type: 1001 },
            ] },
        },
    })
}

fn assert_has(data, key) {
    if !(key in data) {
        throw "The expression evaluated to a falsy value";
    }
}

// `buffer[i]` (undefined beyond its end)
fn at(buffer, i) {
    if i < buffer.len() { buffer[i] } else { () }
}

// The learned devices of one `getIdAndKeyCodeListRsp` packet, added to the endpoint's list;
// the whole list once the last packet arrived.
fn id_list(msg, meta) {
    let data = msg.data;
    assert_has(data, "packetNumber");
    let key = "db_" + msg.endpoint;
    if data.packetNumber == 1 {
        // start to collect and merge list, kept in the store while merging
        store_put(meta, key, []);
    }
    let buffer = data.learnedDevicesList;
    let i = 0;
    while i < data.packetLength {
        let description = #{ id: at(buffer, i), model_type: at(buffer, i + 1), key_codes: [] };
        let keys = at(buffer, i + 2);
        if keys == () {
            break;
        }
        for j in (i + 3)..(i + 3 + keys) {
            description.key_codes.push(at(buffer, j));
        }
        i += 3 + keys;
        let db = store_get(meta, key);
        if db == () {
            throw "Cannot read properties of undefined (reading 'push')";
        }
        db.push(description);
        store_put(meta, key, db);
    }
    if data.packetNumber == data.packetsTotal {
        // last packet, all data collected, can publish
        let result = #{ devices: store_get(meta, key) };
        store_clear(meta, key);
        return result;
    }
}

fn fz() {
    #{
        cluster: "heimanSpecificInfraRedRemote",
        types: ["commandStudyKeyRsp", "commandCreateIdRsp", "commandGetIdAndKeyCodeListRsp"],
        convert: |msg, meta| {
            let data = msg.data;
            switch msg.type {
                "commandStudyKeyRsp" => {
                    assert_has(data, "keyCode");
                    let result = #{
                        action: "learn",
                        action_result: if data.result == 1 { "success" } else { "error" },
                        action_key_code: data.keyCode,
                    };
                    if data.result == 1 {
                        result.action_id = data.id;
                    }
                    result
                }
                "commandCreateIdRsp" => {
                    assert_has(data, "id");
                    assert_has(data, "modelType");
                    let result = #{
                        action: "create",
                        action_result: if data.id == 0xff { "error" } else { "success" },
                        action_model_type: data.modelType,
                    };
                    if data.id != 0xff {
                        result.action_id = data.id;
                    }
                    result
                }
                "commandGetIdAndKeyCodeListRsp" => id_list(msg, meta),
            }
        },
    }
}

fn tz() {
    #{
        key: ["send_key", "create", "learn", "delete", "get_list"],
        convert_set: |key, value, meta| {
            // Don't send a manufacturerCode (otherwise set in herdsman):
            // https://github.com/Koenkk/zigbee-herdsman-converters/pull/2827
            let options = #{ manufacturer_code: () };
            let cluster = "heimanSpecificInfraRedRemote";
            switch key {
                "send_key" => {
                    assert_object(value);
                    [zcl::command(cluster, "sendKey", #{ id: value.id, keyCode: value.key_code }, options)]
                }
                "create" => {
                    assert_object(value);
                    [zcl::command(cluster, "createId", #{ modelType: value.model_type }, options)]
                }
                "learn" => {
                    assert_object(value);
                    [zcl::command(cluster, "studyKey", #{ id: value.id, keyCode: value.key_code }, options)]
                }
                "delete" => {
                    assert_object(value);
                    [zcl::command(cluster, "deleteKey", #{ id: value.id, keyCode: value.key_code }, options)]
                }
                "get_list" => [zcl::command(cluster, "getIdAndKeyCodeList", #{}, options)],
            }
        },
    }
}
