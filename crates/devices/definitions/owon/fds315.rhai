// OWON FDS315 — Fall Detection Sensor
// Port of the zigbee-herdsman-converters definition (src/devices/owon.ts, "FDS315").

// The attributes of fall_detection_settings, in its order: name, ID, type
const SETTINGS = [
    ["bedUpperLeftX", 0x0100, "int16"],
    ["bedUpperLeftY", 0x0101, "int16"],
    ["bedLowerRightX", 0x0102, "int16"],
    ["bedLowerRightY", 0x0103, "int16"],
    ["doorCenterX", 0x0108, "int16"],
    ["doorCenterY", 0x0109, "int16"],
    ["leftFallDetectionRange", 0x010c, "uint16"],
    ["rightFallDetectionRange", 0x010d, "uint16"],
    ["frontFallDetectionRange", 0x010e, "uint16"],
];

device(#{
    zigbee_model: ["FDS315", "FDS315-AH"],
    model: "FDS315",
    vendor: "OWON",
    description: "Fall Detection Sensor",

    exposes: [
        e::enum_("status", access::STATE, ["unoccupied", "occupied", "sitting", "on_the_bed", "low_posture", "falling"]),
        e::numeric("breathing_rate", access::STATE).with_unit("breaths/min").with_description("Breathing rate."),
        e::numeric("location_x", access::STATE).with_unit("cm").with_description("X coordinate of human activity."),
        e::numeric("location_y", access::STATE).with_unit("cm").with_description("Y coordinate of human activity."),
        e::text("fall_detection_settings", access::ALL).with_description("Comma-separated values for bed, door and fall detection settings: bedUpperLeftX, bedUpperLeftY, bedLowerRightX, bedLowerRightY, doorCenterX, doorCenterY, leftFallDetectionRange, rightFallDetectionRange, frontFallDetectionRange. Put -21931 for disabled bed and door."),
    ],

    from_zigbee: [
        fz::identify(),
        #{ cluster: "fallDetectionOwon", types: ["attributeReport", "readResponse"],
           convert: |msg, meta| {
               let result = #{};
               let data = msg.data;
               if data.status != () {
                   let names = ["unoccupied", "occupied", "sitting", "on_the_bed", "low_posture", "falling"];
                   result.status = if data.status < names.len() { names[data.status] } else { `Unknown (${data.status})` };
               }
               for key in ["breathing_rate", "location_x", "location_y"] {
                   if data[key] != () { result[key] = data[key]; }
               }
               let values = global::SETTINGS.map(|s| data[s[0]]);
               if !values.some(|v| v == ()) { result.fall_detection_settings = join(values.map(|v| js_string(v)), ","); }
               result
           } },
    ],
    to_zigbee: [
        #{ key: ["fall_detection_settings"],
           convert_set: |key, value, meta| {
               let values = js_string(value).split(",");
               if values.len() != 9 { throw "Incorrect number of values."; }
               let attributes = [];
               for (setting, i) in global::SETTINGS { attributes.push([setting[1], setting[2], js_number(values[i])]); }
               #{ actions: [zcl::write("fallDetectionOwon", attributes, #{ manufacturer_code: 0x113c })], state: #{ fall_detection_settings: value } }
           },
           convert_get: |key, meta| [zcl::read("fallDetectionOwon", global::SETTINGS.map(|s| s[0]), #{ manufacturer_code: 0x113c })] },
    ],

    extend: [
        custom_cluster("fallDetectionOwon", 64768, #{ "status": #{ id: 0, type: 48 }, "breathing_rate": #{ id: 2, type: 32 }, "location_x": #{ id: 3, type: 41 }, "location_y": #{ id: 4, type: 41 }, "bedUpperLeftX": #{ id: 256, type: 41 }, "bedUpperLeftY": #{ id: 257, type: 41 }, "bedLowerRightX": #{ id: 258, type: 41 }, "bedLowerRightY": #{ id: 259, type: 41 }, "doorCenterX": #{ id: 264, type: 41 }, "doorCenterY": #{ id: 265, type: 41 }, "leftFallDetectionRange": #{ id: 268, type: 33 }, "rightFallDetectionRange": #{ id: 269, type: 33 }, "frontFallDetectionRange": #{ id: 270, type: 33 } }, #{ manufacturer_code: 4412 }),
    ],

    configure: [
        zcl::bind("ssIasZone", #{ endpoint: 1 }),
        zcl::bind("genBasic", #{ endpoint: 1 }),
        zcl::bind("fallDetectionOwon", #{ endpoint: 1 }),
    ],
});
