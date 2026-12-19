// Aqara FP400 — Presence multi-sensor FP400
// Port of the zigbee-herdsman-converters definition (src/devices/lumi.ts, "FP400").
// Endpoint 1 is the room and 2 the light sensor; 3-10 carry the sensor's own zones. Frames,
// polls, areas and zones are native: `crates/devices/src/vendors/lumi/fp400/`.

fn config_cluster() {
    let region = #{ type: "octet_str", write: true };
    let status = [#{ name: "status", type: 0x30 }];
    let zone = [#{ name: "zone", type: 0x4c }];
    custom_cluster("aqaraFp400Config", 0xfc0a, #{
        installationMode: #{ id: 0x0000, type: "enum8", write: true, max: 2 },
        sideInstallation: #{ id: 0x0002, type: "enum8", write: true, max: 3 },
        installationHeight: #{ id: 0x0004, type: "uint16", write: true, max: 0xffff },
        installationHeightMin: #{ id: 0x0005, type: "uint16" },
        installationHeightMax: #{ id: 0x0006, type: "uint16" },
        installationStatus: #{ id: 0x0007, type: "enum8" },
        installationAngle: #{ id: 0x0008, type: "uint8" },
        zones: #{ id: 0x0010, type: "array" },
        entryExitRegion: region + #{ id: 0x0012 },
        interferenceRegion: region + #{ id: 0x0013 },
        monitoringRegion: region + #{ id: 0x0014 },
        humanCountEnabled: #{ id: 0x0023, type: "boolean", write: true },
        aiHighPrecision: #{ id: 0x0029, type: "boolean", write: true },
        aiAdaptiveSensitivity: #{ id: 0x002a, type: "boolean", write: true },
        aiEntryExitRecognition: #{ id: 0x002b, type: "boolean", write: true },
        aiInterferenceRecognition: #{ id: 0x002c, type: "boolean", write: true },
        coordinateReverse: #{ id: 0x002d, type: "enum8", write: true, max: 2 },
        detectionDirection: #{ id: 0x002e, type: "enum8", write: true, max: 1 },
        proximityDistance: #{ id: 0x002f, type: "enum8", write: true, max: 2 },
    }, #{
        manufacturer_code: lumi::MANUFACTURER_CODE,
        commands: #{
            startLearning: #{ id: 0x03, parameters: [] },
            appendZone: #{ id: 0x04, response: 0x05, parameters: zone },
            updateZone: #{ id: 0x06, response: 0x07, parameters: zone },
            removeZone: #{ id: 0x08, response: 0x09, parameters: [#{ name: "zoneId", type: 0x20 }] },
        },
        commands_response: #{
            appendZoneResponse: #{ id: 0x05, parameters: status },
            updateZoneResponse: #{ id: 0x07, parameters: status },
            removeZoneResponse: #{ id: 0x09, parameters: status },
        },
    })
}

fn radar_cluster() {
    custom_cluster("aqaraFp400Radar", 0xfc0b, #{
        childEndpointList: #{ id: 0x0000, type: "array" },
        zoneId: #{ id: 0x0001, type: "uint8" },
        humanCount: #{ id: 0x0002, type: "uint16" },
    }, #{ manufacturer_code: lumi::MANUFACTURER_CODE })
}

fn location_cluster() {
    custom_cluster("aqaraFp400Location", 0xfc0c, #{
        activityState: #{ id: 0x0007, type: "enum8" },
    }, #{
        manufacturer_code: lumi::MANUFACTURER_CODE,
        commands: #{ subscribeLocationData: #{ id: 0x00, parameters: [#{ name: "timeout", type: 0x21 }] } },
    })
}

fn sensitivity_cluster() {
    custom_cluster("aqaraFp400Sensitivity", 0x0080, #{
        presenceSensitivity: #{ id: 0x0000, type: "uint8", write: true, max: 2 },
    })
}

// `attribute` of 0xFC0A, read from endpoint 1 only
fn config(attribute, args) {
    #{ cluster: "aqaraFp400Config", attribute: attribute, manufacturer_code: lumi::MANUFACTURER_CODE, entity_category: "config" } + args
}

fn choice(name, attribute, lookup, description) {
    lumi::fp400_from_room(enum_lookup(config(attribute, #{ name: name, lookup: lookup, description: description })))
}

fn toggle(name, attribute, description) {
    lumi::fp400_from_room(binary(config(attribute, #{ name: name, value_on: ["ON", 1], value_off: ["OFF", 0], description: description })))
}

fn diagnostic(name, attribute, args) {
    config(attribute, #{ name: name, access: "STATE_GET", entity_category: "diagnostic" } + args)
}

fn zone_names() { ["3", "4", "5", "6", "7", "8", "9", "10"] }

// extends of the zones' endpoints, whose configure reads are left out
fn zone_numeric(args) {
    without_configure(numeric(args + #{ endpoint_names: zone_names() }))
}

fn zone_sensitivity(endpoint) {
    without_configure(enum_lookup(#{
        name: "presence_sensitivity", lookup: [["low", 0], ["medium", 1], ["high", 2]],
        cluster: "aqaraFp400Sensitivity", attribute: "presenceSensitivity",
        description: "Presence detection sensitivity in this zone", entity_category: "config", endpoint_name: endpoint,
    }))
}

device(#{
    zigbee_model: ["lumi.models.4447_8295"],
    model: "FP400",
    vendor: "Aqara",
    description: "Presence multi-sensor FP400",
    version: "0.0.1",
    ota: true,

    extend: [
        config_cluster(),
        radar_cluster(),
        location_cluster(),
        sensitivity_cluster(),
        device_endpoints(#{ endpoints: [["1", 1], ["2", 2], ["3", 3], ["4", 4], ["5", 5], ["6", 6], ["7", 7], ["8", 8], ["9", 9], ["10", 10]] }),
        occupancy(#{ endpoint_names: ["1"] }),
        illuminance(#{ endpoint_names: ["2"], reporting: false }),

        // fp400Settings
        choice("installation_mode", "installationMode", [["unknown", 0], ["wall", 1], ["ceiling", 2]], "Whether the sensor hangs on a wall or on the ceiling"),
        choice("side_installation", "sideInstallation", [["unknown", 0], ["wall", 1], ["left_corner", 2], ["right_corner", 3]], "On a wall, whether the sensor sits flat on it or across a corner, seen from the room"),
        lumi::fp400_from_room(numeric(config("installationHeight", #{ name: "installation_height", value_min: 0, value_max: 65535, unit: "mm", description: "Height of the sensor above the floor; installation_height_min and _max give the range it accepts" }))),
        toggle("human_count_enabled", "humanCountEnabled", "Count the people in the room (human_count)"),
        toggle("ai_high_precision", "aiHighPrecision", "Recognise people with the AI model's higher-precision mode"),
        toggle("ai_adaptive_sensitivity", "aiAdaptiveSensitivity", "Let the AI model adjust the detection sensitivity to the room"),
        toggle("ai_entry_exit_recognition", "aiEntryExitRecognition", "Let the AI model find the room's doorways"),
        toggle("ai_interference_recognition", "aiInterferenceRecognition", "Let the AI model find sources of false movement such as fans"),
        choice("coordinate_reverse", "coordinateReverse", [["disabled", 0], ["enabled", 1], ["auto", 2]], "Swap left and right in the target positions; auto leaves it to the sensor"),
        choice("detection_direction", "detectionDirection", [["omnidirectional", 0], ["left_right", 1]], "Which movements the sensor reports: left_right adds left_in, left_out, right_in and right_out"),
        choice("proximity_distance", "proximityDistance", [["far", 0], ["medium", 1], ["near", 2]], "How close someone has to come before the sensor reports them approaching"),
        lumi::fp400_from_room(enum_lookup(#{ name: "presence_sensitivity", cluster: "aqaraFp400Sensitivity", attribute: "presenceSensitivity", lookup: [["low", 0], ["medium", 1], ["high", 2]], entity_category: "config", description: "How readily the sensor takes movement for presence" })),
        // the sensor reports a minimum of 10 s (absence_timeout_bounds), yet takes 0 like the Aqara app sends
        lumi::fp400_from_room(numeric(#{ name: "absence_timeout", cluster: "msOccupancySensing", attribute: #{ id: 0x0003, type: "uint16" }, value_min: 0, value_max: 300, value_step: 1, unit: "s", entity_category: "config", description: "Seconds without any detection before the room is reported empty" })),

        // fp400Room
        enum_lookup(diagnostic("installation_status", "installationStatus", #{
            lookup: [["level_facing_up", 0], ["level_tilted_facing_up", 1], ["level_reverse_tilted_facing_up", 2], ["side_facing_forward", 3], ["side_reverse_facing_forward", 4], ["top_facing_down", 5], ["tilted_facing_down", 6], ["reverse_tilted_facing_down", 7], ["invalid", 8]],
            description: "Orientation measured by the sensor's tilt sensor",
        })),
        numeric(diagnostic("installation_angle", "installationAngle", #{ unit: "°", description: "Tilt from horizontal measured by the sensor" })),
        numeric(diagnostic("installation_height_min", "installationHeightMin", #{ unit: "mm", description: "Lowest mounting height the sensor accepts (0: it gives no limit)" })),
        numeric(diagnostic("installation_height_max", "installationHeightMax", #{ unit: "mm", description: "Highest mounting height the sensor accepts (0: it gives no limit)" })),
        lumi::fp400_from_room(numeric(#{ name: "human_count", cluster: "aqaraFp400Radar", attribute: "humanCount", access: "STATE_GET", manufacturer_code: lumi::MANUFACTURER_CODE, description: "People in the room as the radar counts them; a pet can count too" })),
        lumi::fp400_from_room(enum_lookup(#{ name: "activity_state", lookup: [["none", 0], ["active", 1], ["still", 2]], cluster: "aqaraFp400Location", attribute: "activityState", access: "STATE_GET", manufacturer_code: lumi::MANUFACTURER_CODE, description: "Whether people in the room are moving; none when nobody is there" })),
        lumi::fp400_room(),

        lumi::fp400_areas(),

        // fp400NativeZones
        lumi::fp400_native_zones(),
        zone_numeric(#{ name: "zone_id", cluster: "aqaraFp400Radar", attribute: "zoneId", access: "STATE_GET", manufacturer_code: lumi::MANUFACTURER_CODE, entity_category: "diagnostic", description: "Zone carried by this endpoint" }),
        occupancy(#{ endpoint_names: zone_names(), reporting: false }),
        zone_numeric(#{ name: "human_count", cluster: "aqaraFp400Radar", attribute: "humanCount", access: "STATE_GET", manufacturer_code: lumi::MANUFACTURER_CODE, description: "People the sensor counts in this zone" }),
        zone_sensitivity("3"),
        zone_sensitivity("4"),
        zone_sensitivity("5"),
        zone_sensitivity("6"),
        zone_sensitivity("7"),
        zone_sensitivity("8"),
        zone_sensitivity("9"),
        zone_sensitivity("10"),
        zone_numeric(#{ name: "absence_timeout", cluster: "msOccupancySensing", attribute: #{ id: 0x0003, type: "uint16" }, value_min: 0, value_max: 300, unit: "s", entity_category: "config", description: "Seconds without any detection before this zone is reported empty" }),
        lumi::fp400_zones_poll(),

        identify(),
        lumi::zigbee_ota(),
        // the sensor never needs a default response: it would be sent for each 0x8A / 0x8B frame
        skip_default_response(),
    ],
});
