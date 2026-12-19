// Extends of herdsman's src/lib/bosch.ts used by several kinds of devices. What scripts can't
// express is native (`bosch::`, crates/devices/src/vendors/bosch/).

// manufacturerOptions
fn manufacturer_options() {
    #{ manufacturer_code: bosch::MANUFACTURER_CODE, send_policy: "immediate" }
}

// The keys of a lookup `[[key, value], ..]` (`Object.keys`)
fn keys(lookup) {
    let keys = [];
    for entry in lookup { keys.push(entry[0]); }
    keys
}

// A writable attribute of a custom cluster; `max` as in herdsman, () without one
fn attribute(id, data_type, max) {
    let attribute = #{ id: id, type: data_type, write: true };
    if max != () { attribute.max = max; }
    attribute
}

// The same with Bosch's manufacturer code on the attribute (the cluster has none)
fn bosch_attribute(id, data_type, max) {
    attribute(id, data_type, max) + #{ manufacturer_code: bosch::MANUFACTURER_CODE }
}

// `"zonestatus" in msg.data ? msg.data.zonestatus : msg.data.zoneStatus`
fn zone_status(msg) {
    msg.data.zonestatus ?? msg.data.zoneStatus
}

// boschGeneralExtend.batteryWithPercentageAndLowStatus()
fn battery_with_percentage_and_low_status() {
    battery_with_percentage_reporting(false)
}

// .. with `percentageReportingConfig`
fn battery_with_percentage_reporting(config) {
    battery(#{ percentage: true, percentage_reporting_config: config, low_status: true,
               low_status_reporting_config: #{ min: "MIN", max: "MAX", change: () } })
}

// --- boschGeneralEnergyDeviceExtend ---

// customMeteringCluster()
fn custom_metering_cluster() {
    custom_cluster("seMetering", 0x0702, #{}, #{ commands: #{ resetEnergyMeters: #{ id: 0x80, parameters: [] } } })
}

// resetEnergyMeters()
fn reset_energy_meters() {
    extend(#{
        exposes: [e::enum_("reset_energy_meters", access::SET, ["reset"])
            .with_description("Triggers the reset of all energy meters on the device to 0 kWh")
            .with_category("config")],
        to_zigbee: [#{
            key: ["reset_energy_meters"],
            convert_set: |key, value, meta| zcl::command("seMetering", "resetEnergyMeters", #{}, manufacturer_options()),
        }],
    })
}

const OFF_ON = [["OFF", 0], ["ON", 1]];

// autoOff(): no expose while the relay BMCT-RZ is in pulsed mode (or its mode isn't known)
fn auto_off() {
    extend(#{
        exposes: |device, options| {
            if is_dummy_device(device) { return []; }
            if device.model_id == "RBSH-MMR-ZB-EU"
                && cluster_attribute_value(device.get_endpoint(1), "boschEnergyDevice", "pulseLength") != 0 {
                return [];
            }
            [
                e::binary("auto_off_enabled", access::ALL, "ON", "OFF")
                    .with_label("Enable auto-off")
                    .with_description("Enable/disable the automatic turn-off feature")
                    .with_category("config"),
                e::numeric("auto_off_time", access::ALL)
                    .with_label("Auto-off time")
                    .with_description("Turn off the output after the specified amount of time. Only in action when the automatic turn-off is enabled.")
                    .with_unit("min").with_value_min(0).with_value_max(720).with_value_step(0.5)
                    .with_category("config"),
            ]
        },
        from_zigbee: [#{
            cluster: "boschEnergyDevice", types: ["attributeReport", "readResponse"],
            convert: |msg, meta| {
                let result = #{};
                let data = msg.data;
                if data.autoOffEnabled != () { result.auto_off_enabled = get_from_lookup_by_value(data.autoOffEnabled, global::OFF_ON); }
                if data.autoOffTime != () { result.auto_off_time = data.autoOffTime / 60.0; }
                result
            },
        }],
        to_zigbee: [#{
            key: ["auto_off_enabled", "auto_off_time"],
            convert_set: |key, value, meta| {
                let attribute = if key == "auto_off_enabled" {
                    ["autoOffEnabled", get_from_lookup(value, global::OFF_ON)]
                } else {
                    ["autoOffTime", to_number(value) * 60]
                };
                let state = #{};
                state[key] = value;
                #{ actions: [zcl::write("boschEnergyDevice", [attribute])], state: state }
            },
            convert_get: |key, meta| zcl::read("boschEnergyDevice", [if key == "auto_off_enabled" { "autoOffEnabled" } else { "autoOffTime" }]),
        }],
        configure: [
            zcl::setup_binding("boschEnergyDevice"),
            zcl::setup_reading("boschEnergyDevice", ["autoOffEnabled", "autoOffTime"]),
        ],
    })
}

// --- boschGeneralSensorDeviceExtend ---

// testMode({testModeDescription, sensitivityLevelToUse, defaultTimeout, zoneStatusBit}):
// `default_timeout` only with `variableTimeoutSupported`
fn test_mode(args) {
    let sensitivity = args.sensitivity_level;
    let variable_timeout = args.default_timeout != ();
    let default_timeout = args.default_timeout ?? 0;
    let mask = 1 << (args.zone_status_bit ?? 8);
    let exposes = [e::binary("test_mode", access::ALL, "ON", "OFF").with_description(args.description).with_category("config")];
    if variable_timeout {
        exposes.push(e::numeric("test_mode_timeout", access::ALL)
            .with_description(`Determines how long the test mode should be activated. The default length is ${default_timeout} seconds.`)
            .with_value_min(1).with_value_max(255).with_unit("seconds").with_category("config"));
    }
    extend(#{
        exposes: exposes,
        from_zigbee: [#{
            cluster: "ssIasZone", types: ["commandStatusChangeNotification", "attributeReport", "readResponse"],
            convert: |msg, meta| {
                let status = zone_status(msg);
                if status == () { return (); }
                #{ test_mode: if (status & mask) > 0 { "ON" } else { "OFF" } }
            },
        }],
        to_zigbee: [#{
            key: ["test_mode", "test_mode_timeout"],
            convert_set: |key, value, meta| {
                if key == "test_mode_timeout" { return #{ state: #{ test_mode_timeout: value } }; }
                if value != "ON" { return zcl::command("ssIasZone", "initNormalOpMode", #{}); }
                let actions = [];
                let timeout = meta.state.test_mode_timeout;
                if timeout == () {
                    timeout = default_timeout;
                    actions.push(zcl::publish_state(#{ test_mode_timeout: timeout }));
                }
                actions.push(zcl::command("ssIasZone", "initTestMode",
                    #{ testModeDuration: to_number(timeout), currentZoneSensitivityLevel: sensitivity }));
                actions
            },
            convert_get: |key, meta| {
                if key == "test_mode" { return zcl::read("ssIasZone", ["zoneStatus"]); }
                if meta.state.test_mode_timeout == () { return zcl::publish_state(#{ test_mode_timeout: default_timeout }); }
                []
            },
        }],
        configure: [zcl::setup_binding("ssIasZone"), zcl::setup_reading("ssIasZone", ["zoneStatus"])],
    })
}
