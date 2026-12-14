// Lonsonho QS-Zigbee-C03 — Curtain/blind motor controller
// Port of the zigbee-herdsman-converters definition (src/devices/lonsonho.ts, "QS-Zigbee-C03").

device(#{
    fingerprint: [
        #{ model_id: "TS130F", manufacturer_name: "_TZ3000_zirycpws" },
        #{ model_id: "TS130F", manufacturer_name: "_TZ3210_ol1uhvza" },
    ],
    model: "QS-Zigbee-C03",
    vendor: "Lonsonho",
    description: "Curtain/blind motor controller",

    exposes: [
        e::cover().with_position(),
        e::enum_("moving", access::STATE, ["UP", "STOP", "DOWN"]),
        e::binary("calibration", access::ALL, "ON", "OFF"),
        e::binary("motor_reversal", access::ALL, "ON", "OFF"),
        e::numeric("calibration_time", access::STATE).with_unit("s").with_description("Calibration time"),
    ],

    // qsZigbeeC03Fz.cover_position_tilt, qsZigbeeC03Tz.cover_state / cover_position_tilt
    extend: [
        tuya::qs_zigbee_c03_cover(#{ cover_inverted: true }),
        extend(#{ from_zigbee: [tuya::fz_cover_options()], to_zigbee: [tuya::tz_cover_calibration(), tuya::tz_cover_reversal()] }),
        tuya::cover_cluster(),
        tuya::cover_switch_type(),
    ],
});
