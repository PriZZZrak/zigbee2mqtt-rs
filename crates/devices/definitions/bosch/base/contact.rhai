// boschDoorWindowContactExtend (herdsman's src/lib/bosch.ts)

import "general";

const CLUSTER = "boschDoorWindowContactCluster";

// doorWindowContactCluster()
fn door_window_contact_cluster() {
    custom_cluster("boschDoorWindowContactCluster", 0xfcad, #{
        breakFunctionEnabled: general::bosch_attribute(0x0000, "uint8", 0xff),
        breakFunctionState: general::bosch_attribute(0x0001, "uint8", 0xff),
        breakFunctionTimeout: general::bosch_attribute(0x0002, "uint8", 0xff),
        vibrationDetectionEnabled: general::bosch_attribute(0x0004, "uint8", 0xff),
        vibrationDetectionSensitivity: general::bosch_attribute(0x0005, "uint8", 0xff),
        unknownOne: general::bosch_attribute(0x0007, "uint8", 0xff),
        unknownTwo: general::bosch_attribute(0x0008, "uint16", 0xffff),
        unknownThree: general::bosch_attribute(0x0009, "uint8", 0xff),
        unknownFour: general::bosch_attribute(0x000a, "uint8", 0xff),
    })
}

// reportContactState()
fn report_contact_state() {
    ias_zone_alarm(#{ zone_type: "contact", zone_attributes: ["alarm_1"], description: "Indicates whether the device detected an open or closed door/window" })
}

// reportButtonActions({doublePressSupported})
fn report_button_actions(double_press_supported) {
    let lookup = [["long_press", 2], ["single_press", 1], ["none", 0]];
    if double_press_supported { lookup = [["double_press", 8]] + lookup; }
    extend(#{
        exposes: [e::enum_("action", access::STATE, general::keys(lookup))
            .with_description("Indicates button presses on the device").with_category("diagnostic")],
        from_zigbee: [#{
            cluster: "ssIasZone", types: ["commandStatusChangeNotification", "attributeReport", "readResponse"],
            convert: |msg, meta| {
                let status = general::zone_status(msg);
                if status == () { return (); }
                #{ action: get_from_lookup_by_value(status >> 11, lookup) }
            },
        }],
        configure: [zcl::setup_binding("ssIasZone"), zcl::setup_reading("ssIasZone", ["zoneStatus"])],
    })
}

const ON_OFF = [["ON", 1], ["OFF", 0]];
const BREAK_STATE = [["break_active", 1], ["idle", 0]];

// breakFunctionality()
fn break_functionality() {
    let attributes = #{ break_function_enabled: "breakFunctionEnabled", break_function_timeout: "breakFunctionTimeout", break_function_state: "breakFunctionState" };
    extend(#{
        exposes: [
            e::binary("break_function_enabled", access::ALL, "ON", "OFF")
                .with_label("Break function")
                .with_description("Activate the break function by pressing the operating button on the door/window contact twice. This means that the device temporarily stops reading the sensors.")
                .with_category("config"),
            e::numeric("break_function_timeout", access::ALL)
                .with_label("Automatic time limit for breaks")
                .with_description("Here you can define how long the break function is activated for the door/window contact. Once the time limit has expired, the break ends automatically. The LED on the device will flash orange as long as the break is activated when this setting is being used.")
                .with_value_min(1).with_value_max(15).with_unit("minutes")
                .with_preset("disable", (), "Disable automatic time limit")
                .with_category("config"),
            e::enum_("break_function_state", access::STATE_GET, ["break_active", "idle"])
                .with_label("Break function state")
                .with_description("Indicates whether the device is in break mode or not"),
        ],
        from_zigbee: [#{
            cluster: global::CLUSTER, types: ["attributeReport", "readResponse"],
            convert: |msg, meta| {
                let result = #{};
                let data = msg.data;
                if data.breakFunctionEnabled != () { result.break_function_enabled = get_from_lookup_by_value(data.breakFunctionEnabled, global::ON_OFF); }
                if data.breakFunctionTimeout != () { result.break_function_timeout = if data.breakFunctionTimeout == 0xff { () } else { data.breakFunctionTimeout }; }
                if data.breakFunctionState != () { result.break_function_state = get_from_lookup_by_value(data.breakFunctionState, global::BREAK_STATE); }
                result
            },
        }],
        to_zigbee: [#{
            key: ["break_function_enabled", "break_function_timeout", "break_function_state"],
            convert_set: |key, value, meta| {
                if key == "break_function_state" { return []; }
                let raw = if key == "break_function_enabled" {
                    get_from_lookup(value, global::ON_OFF)
                } else if value == () {
                    0xff
                } else {
                    to_number(value)
                };
                let state = #{};
                state[key] = value;
                #{ actions: [zcl::write(global::CLUSTER, [[attributes[key], raw]])], state: state }
            },
            convert_get: |key, meta| zcl::read(global::CLUSTER, [attributes[key]]),
        }],
        configure: [zcl::setup_reading(global::CLUSTER, ["breakFunctionEnabled", "breakFunctionTimeout", "breakFunctionState"])],
    })
}

const SENSITIVITY = [["very_high", 5], ["high", 4], ["medium", 3], ["moderate", 2], ["low", 1]];

// vibrationDetection()
fn vibration_detection() {
    extend(#{
        exposes: [
            e::binary("vibration_detection_enabled", access::ALL, "ON", "OFF")
                .with_label("Vibration detection")
                .with_description("Activate the vibration detection to detect vibrations at the window or door via the integrated sensor as well")
                .with_category("config"),
            e::enum_("vibration_detection_sensitivity", access::ALL, general::keys(global::SENSITIVITY))
                .with_label("Vibration detection sensitivity")
                .with_description("Set the sensitivity of the vibration detection sensor")
                .with_category("config"),
            e::binary("vibration", access::STATE_GET, true, false).with_description("Indicates whether the device detected vibration"),
        ],
        from_zigbee: [
            #{
                cluster: global::CLUSTER, types: ["attributeReport", "readResponse"],
                convert: |msg, meta| {
                    let result = #{};
                    let data = msg.data;
                    if data.vibrationDetectionEnabled != () { result.vibration_detection_enabled = get_from_lookup_by_value(data.vibrationDetectionEnabled, global::ON_OFF); }
                    if data.vibrationDetectionSensitivity != () { result.vibration_detection_sensitivity = get_from_lookup_by_value(data.vibrationDetectionSensitivity, global::SENSITIVITY); }
                    result
                },
            },
            #{
                cluster: "ssIasZone", types: ["commandStatusChangeNotification", "attributeReport", "readResponse"],
                convert: |msg, meta| {
                    let status = general::zone_status(msg);
                    if status == () { return (); }
                    #{ vibration: (status & 0x02) > 0 }
                },
            },
        ],
        to_zigbee: [#{
            key: ["vibration_detection_enabled", "vibration_detection_sensitivity", "vibration"],
            convert_set: |key, value, meta| switch key {
                "vibration_detection_enabled" => #{
                    actions: [zcl::write(global::CLUSTER, [["vibrationDetectionEnabled", get_from_lookup(value, global::ON_OFF)]])],
                    state: #{ vibration_detection_enabled: value },
                },
                "vibration_detection_sensitivity" => #{
                    actions: [zcl::write(global::CLUSTER, [["vibrationDetectionSensitivity", get_from_lookup(value, global::SENSITIVITY)]])],
                    state: #{ vibration_detection_sensitivity: value },
                },
                _ => [],
            },
            convert_get: |key, meta| switch key {
                "vibration_detection_enabled" => zcl::read(global::CLUSTER, ["vibrationDetectionEnabled"]),
                "vibration_detection_sensitivity" => zcl::read(global::CLUSTER, ["vibrationDetectionSensitivity"]),
                _ => zcl::read("ssIasZone", ["zoneStatus"]),
            },
        }],
        configure: [
            zcl::setup_binding("ssIasZone"),
            zcl::setup_reading("ssIasZone", ["zoneStatus"]),
            // Bosch's controller lowers the default sensitivity, which was too high (once)
            zcl::computed(|meta| if meta.device.meta.newDefaultSensitivityApplied == () {
                [
                    zcl::write(global::CLUSTER, [["vibrationDetectionSensitivity", 3]], #{ endpoint: 1 }),
                    zcl::set_device_meta("newDefaultSensitivityApplied", true),
                ]
            } else { [] }),
            // Bosch's controller writes it too, the meaning is unknown
            zcl::write(global::CLUSTER, [["unknownOne", 0]], #{ endpoint: 1 }),
            zcl::setup_reading(global::CLUSTER, ["vibrationDetectionEnabled", "vibrationDetectionSensitivity"]),
        ],
    })
}
