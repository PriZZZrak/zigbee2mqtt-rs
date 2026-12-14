// Girier TS0601_GIRIER — Ceiling presence sensor
// Port of the zigbee-herdsman-converters definition (src/devices/girier.ts, "TS0601_GIRIER").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE28C1000000_ntqql63p" },
    ],
    model: "TS0601_GIRIER",
    vendor: "Girier",
    description: "Ceiling presence sensor",

    exposes: [
        e::occupancy(),
        e::binary("presence", access::STATE, true, false).with_description("Indicates whether the device detected presence"),
        e::enum_("presence_state", access::STATE, ["absence", "presence", "sensor_close"]).with_description("Presence state reported by the sensor"),
        e::numeric("presence_delay", access::STATE_SET).with_unit("s").with_description("Delay before reporting absence").with_value_min(0).with_value_max(1800).with_value_step(1),
        e::numeric("detection_distance", access::STATE_SET).with_unit("m").with_description("Maximum enabled detection zone in 0.7 m steps; 0 disables all zones").with_value_min(0).with_value_max(7).with_value_step(0.7),
    ],

    extend: [
        tuya::base(#{ query_on_configure: true }),
        tuya::datapoints([
            [1, (), #{ from: |v, meta| #{
                presence: v == 1 || v == 2,
                occupancy: v == 1 || v == 2,
                presence_state: if v == 0 { "absence" } else if v == 1 { "presence" } else if v == 2 { "sensor_close" } else { () },
            } }],
            [106, "presence_delay", #{
                from: |v, meta| v,
                to: |v, meta| {
                    assert_number(v);
                    let integer = type_of(v) == "i64" || (type_of(v) == "f64" && v.fraction() == 0.0);
                    if !integer || v < 0 || v > 1800 {
                        throw "presence_delay must be an integer between 0 and 1800";
                    }
                    v
                },
            }],
            // one byte per 0.7 m zone, the enabled zones first
            [117, "detection_distance", #{
                from: |v, meta| {
                    if v.len() != 10 || v.some(|z| z != 0 && z != 1) { return (); }
                    let count = v.filter(|z| z == 1).len();
                    // a noncontiguous mask is not one maximum distance
                    for i in 0..10 {
                        if v[i] != (if i < count { 1 } else { 0 }) { return (); }
                    }
                    (count * 7).to_float() / 10.0
                },
                to: |v, meta| {
                    assert_number(v);
                    let count = (v / 0.7).round();
                    if v < 0 || v > 7 || (v / 0.7 - count).abs() > 1e-8 {
                        throw "detection_distance must be between 0 and 7 m in 0.7 m steps";
                    }
                    let zones = [];
                    for i in 0..10 { zones.push(if i < count { 1 } else { 0 }); }
                    zones
                },
            }],
        ], #{ send_command: "dataRequest" }),
    ],
});
