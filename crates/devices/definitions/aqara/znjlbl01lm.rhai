// Aqara ZNJLBL01LM — Roller shade driver E1
// Port of the zigbee-herdsman-converters definition (src/devices/lumi.ts, "ZNJLBL01LM").

const LUMI = #{ manufacturer_code: 0x115f };

// lumi_curtain_battery / lumi_curtain_charging_status: get only, the value comes as a report
fn tz_lumi_get(key, attribute) {
    #{ key: [key], convert_get: |key, meta| [zcl::read("manuSpecificLumi", [attribute], global::LUMI)] }
}

device(#{
    zigbee_model: ["lumi.curtain.acn002"],
    model: "ZNJLBL01LM",
    vendor: "Aqara",
    description: "Roller shade driver E1",
    white_label: [#{ vendor: "Aqara", model: "RSD-M01" }],
    ota: true,

    exposes: [
        e::cover().with_position().set_access("state", access::ALL),
        e::battery().with_access(access::STATE_GET),
        e::device_temperature(),
        e::binary("charging_status", access::STATE_GET, true, false).with_description("The current charging status."),
        e::binary("reverse_direction", access::ALL, true, false).with_description("Whether the curtain direction is inverted"),
        e::enum_("motor_state", access::STATE, ["closing", "opening", "stopped", "blocked"]).with_description("The current state of the motor."),
        e::binary("running", access::STATE, true, false).with_description("Whether the motor is moving or not"),
    ],

    from_zigbee: [lumi::fz_curtain_position(), lumi::fz_curtain_status(), lumi::fz_curtain_options(), lumi::fz_specific()],
    to_zigbee: [
        lumi::tz_curtain_position_state(),
        tz_lumi_get("battery", 0x040a),
        tz_lumi_get("charging_status", 0x0409),
        lumi::tz_curtain_reverse(),
    ],

    configure: [
        zcl::set_power_source("Battery"),
        zcl::read("manuSpecificLumi", [0x040a], #{ manufacturer_code: lumi::MANUFACTURER_CODE, endpoint: 1 }),
    ],

    extend: [
        lumi::manu_specific_cluster(),
        quirk_add_endpoint_cluster(#{ endpoint_id: 1, input_clusters: ["manuSpecificLumi"] }),
        lumi::zigbee_ota(),
        // lumiMotorSpeed
        enum_lookup(#{
            name: "motor_speed",
            lookup: [["low", 0], ["medium", 1], ["high", 2]],
            cluster: "manuSpecificLumi",
            attribute: #{ id: 0x0408, type: 0x20 },
            description: "Controls the motor speed",
            entity_category: "config",
            manufacturer_code: lumi::MANUFACTURER_CODE,
        }),
        lumi::read_position_on_report("genMultistateOutput"),
    ],
});
