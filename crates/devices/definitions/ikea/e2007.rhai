// IKEA E2007 — STARKVIND air purifier
// Port of the zigbee-herdsman-converters definition (src/devices/ikea.ts, "E2007").

const CLUSTER = "manuSpecificIkeaAirPurifier";
const IKEA = #{ manufacturer_code: 0x117c };

// The EU air quality index of PM2.5, with the German IAQ labels
fn air_quality(pm25) {
    if pm25 <= 10 { "excellent" }
    else if pm25 <= 20 { "good" }
    else if pm25 <= 25 { "moderate" }
    else if pm25 <= 50 { "poor" }
    else if pm25 <= 75 { "unhealthy" }
    else if pm25 <= 800 { "hazardous" }
    else if pm25 < 65535 { "out_of_range" }
    else { "unknown" }
}

// `fanMode` / `fanSpeed` 10 to 50 are the speeds 1 to 9
fn speed(value) { ((value - 5) * 2) / 10.0 }

fn exposes() {
    [
        e::fan().with_state("fan_state").with_modes(["off", "auto", "1", "2", "3", "4", "5", "6", "7", "8", "9"]),
        e::numeric("fan_speed", access::STATE_GET).with_value_min(0).with_value_max(9).with_description("Current fan speed"),
        e::numeric("pm25", access::STATE_GET).with_label("PM25").with_unit("µg/m³")
            .with_description("Measured PM2.5 (particulate matter) concentration"),
        e::enum_("air_quality", access::STATE_GET, ["excellent", "good", "moderate", "poor", "unhealthy", "hazardous", "out_of_range", "unknown"])
            .with_description("Calculated air quality"),
        e::binary("led_enable", access::ALL, true, false).with_description("Controls the LED").with_category("config"),
        e::binary("child_lock", access::ALL, "LOCK", "UNLOCK").with_description("Controls physical input on the device").with_category("config"),
        e::binary("replace_filter", access::STATE_GET, true, false)
            .with_description("Indicates if the filter is older than 6 months and needs replacing").with_category("diagnostic"),
        e::numeric("filter_age", access::STATE_GET).with_unit("minutes")
            .with_description("Duration the filter has been used").with_category("diagnostic"),
        e::numeric("device_age", access::STATE_GET).with_unit("minutes")
            .with_description("Duration the air purifier has been used").with_category("diagnostic"),
    ]
}

fn state_of(data) {
    let state = #{};
    let pm25 = data.particulateMatter25Measurement;
    if pm25 != () {
        state.pm25 = if pm25 == 65535 { -1 } else { pm25 };
        state.air_quality = air_quality(pm25);
    }
    if data.filterRunTime != () {
        // 6 months in minutes
        state.replace_filter = data.filterRunTime >= 259200;
        state.filter_age = data.filterRunTime;
    }
    if data.deviceRunTime != () { state.device_age = data.deviceRunTime; }
    if data.controlPanelLight != () { state.led_enable = data.controlPanelLight == 0; }
    if data.childLock != () { state.child_lock = if data.childLock == 0 { "UNLOCK" } else { "LOCK" }; }
    if data.fanSpeed != () { state.fan_speed = if data.fanSpeed >= 10 { speed(data.fanSpeed) } else { 0 }; }
    let mode = data.fanMode;
    if mode != () {
        state.fan_mode = if mode >= 10 { js_string(speed(mode)) } else if mode == 1 { "auto" } else { "off" };
        state.fan_state = if state.fan_mode == "off" { "OFF" } else { "ON" };
    }
    state
}

fn set_fan(key, value) {
    let mode = js_string(value).to_lower();
    if key == "fan_state" && mode == "on" { mode = "auto"; }
    let raw = switch mode { "off" => 0, "auto" => 1, _ => js_number(mode) / 2 * 10 + 5 };
    #{ actions: [zcl::write(global::CLUSTER, [["fanMode", raw]], global::IKEA)],
       state: #{ fan_mode: mode, fan_state: if mode == "off" { "OFF" } else { "ON" } } }
}

// ikeaAirPurifier()
fn air_purifier() {
    let report = |attribute, min, change| zcl::report(global::CLUSTER,
        [#{ attribute: attribute, min: min, max: 3600, change: change }], #{ endpoint: 1, manufacturer_code: 0x117c });
    extend(#{
        exposes: exposes(),
        from_zigbee: [#{
            cluster: global::CLUSTER, types: ["attributeReport", "readResponse"],
            convert: |msg, meta| state_of(msg.data),
        }],
        to_zigbee: [
            #{ key: ["fan_mode", "fan_state"],
               convert_set: |key, value, meta| set_fan(key, value),
               convert_get: |key, meta| zcl::read(global::CLUSTER, ["fanMode"]) },
            #{ key: ["fan_speed"], convert_get: |key, meta| zcl::read(global::CLUSTER, ["fanSpeed"]) },
            #{ key: ["pm25", "air_quality"], convert_get: |key, meta| zcl::read(global::CLUSTER, ["particulateMatter25Measurement"]) },
            #{ key: ["replace_filter", "filter_age"], convert_get: |key, meta| zcl::read(global::CLUSTER, ["filterRunTime"]) },
            #{ key: ["device_age"], convert_get: |key, meta| zcl::read(global::CLUSTER, ["deviceRunTime"]) },
            #{ key: ["child_lock"],
               convert_set: |key, value, meta| {
                   assert_string(value);
                   let lock = value.to_lower();
                   #{ actions: [zcl::write(global::CLUSTER, [["childLock", if lock == "unlock" { 0 } else { 1 }]], global::IKEA)],
                      state: #{ child_lock: if lock == "lock" { "LOCK" } else { "UNLOCK" } } }
               },
               convert_get: |key, meta| zcl::read(global::CLUSTER, ["childLock"]) },
            #{ key: ["led_enable"],
               convert_set: |key, value, meta| {
                   let enable = js_truthy(value);
                   #{ actions: [zcl::write(global::CLUSTER, [["controlPanelLight", if enable { 0 } else { 1 }]], global::IKEA)],
                      state: #{ led_enable: enable } }
               },
               convert_get: |key, meta| zcl::read(global::CLUSTER, ["controlPanelLight"]) },
        ],
        configure: [
            zcl::bind(global::CLUSTER, #{ endpoint: 1 }),
            report.call("particulateMatter25Measurement", 60, 1),
            report.call("filterRunTime", 3600, 0),
            report.call("fanMode", 0, 1),
            report.call("fanSpeed", 0, 1),
            zcl::read(global::CLUSTER, ["controlPanelLight", "childLock", "filterRunTime"], #{ endpoint: 1 }),
        ],
        override_ha_discovery_payload: |payload, options| {
            if type_of(payload.percentage_command_topic) == "string" && payload.percentage_command_topic.ends_with("/set/fan_mode") {
                payload.percentage_value_template = `{% if "fan_speed" in value_json %}{{ value_json["fan_speed"] }}{% endif %}`;
            }
            payload
        },
    })
}

device(#{
    zigbee_model: ["STARKVIND Air purifier", "STARKVIND Air purifier table"],
    model: "E2007",
    vendor: "IKEA",
    description: "STARKVIND air purifier",
    white_label: [
        #{ vendor: "IKEA", model: "E2006", description: "STARKVIND air purifier table", fingerprint: [#{ model_id: "STARKVIND Air purifier table" }] },
    ],
    ota: true,

    extend: [
        custom_cluster("manuSpecificIkeaUnknown", 64636, #{  }, #{ manufacturer_code: 4476 }),
        custom_cluster("manuSpecificIkeaAirPurifier", 64637, #{ "filterRunTime": #{ id: 0, type: 35, write: true, max: 4294967295 }, "replaceFilter": #{ id: 1, type: 32, write: true, max: 255 }, "filterLifeTime": #{ id: 2, type: 35, write: true, max: 4294967295 }, "controlPanelLight": #{ id: 3, type: 16, write: true }, "particulateMatter25Measurement": #{ id: 4, type: 33, write: true, max: 65535 }, "childLock": #{ id: 5, type: 16, write: true }, "fanMode": #{ id: 6, type: 32, write: true, max: 255 }, "fanSpeed": #{ id: 7, type: 32, write: true, max: 255 }, "deviceRunTime": #{ id: 8, type: 35, write: true, max: 4294967295 } }, #{ manufacturer_code: 4476 }),
        air_purifier(),
        identify(),
    ],
});
