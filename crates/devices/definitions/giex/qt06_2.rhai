// GIEX QT06_2 — Water irrigation valve
// Port of the zigbee-herdsman-converters definition (src/devices/giex.ts) with its legacy
// converters (lib/legacy.ts `giexWaterValve`, the base module local.rhai).

import "local";

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_a7sghmms" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_a7sghmms" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_7ytb3h8u" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_7ytb3h8u" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_7ytb3h8u" },
    ],
    model: "QT06_2",
    vendor: "GIEX",
    description: "Water irrigation valve",
    white_label: [#{
        vendor: "GIEX", model: "GX02", description: "Water valve",
        fingerprint: [#{ manufacturer_name: "_TZE204_7ytb3h8u" }, #{ manufacturer_name: "_TZE284_7ytb3h8u" }, #{ manufacturer_name: "_TZE200_7ytb3h8u" }],
    }],

    exposes: [
        e::battery(),
        e::binary("state", access::STATE_SET, "ON", "OFF").with_description("State"),
        e::enum_("mode", access::STATE_SET, ["duration", "capacity"]).with_description("Irrigation mode"),
        e::numeric("cycle_irrigation_num_times", access::STATE_SET).with_value_min(0).with_value_max(100)
            .with_description("Number of cycle irrigation times, set to 0 for single cycle"),
        e::text("irrigation_start_time", access::STATE).with_description("Last irrigation start time"),
        e::text("irrigation_end_time", access::STATE).with_description("Last irrigation end time"),
        e::text("last_irrigation_duration", access::STATE).with_description("Last irrigation duration"),
        e::numeric("water_consumed", access::STATE).with_unit("L").with_description("Last irrigation water consumption"),
        e::numeric("irrigation_target", access::STATE_SET).with_value_min(0).with_value_max(43200).with_unit("seconds or litres")
            .with_description("Irrigation target, duration in seconds or capacity in litres (depending on mode), set to 0 to leave the valve on indefinitely, for safety reasons the target will be forced to a minimum of 10 seconds in duration mode"),
        e::numeric("cycle_irrigation_interval", access::STATE_SET).with_value_min(0).with_value_max(43200).with_unit("sec")
            .with_description("Cycle irrigation interval"),
    ],

    from_zigbee: [local::fz_water_valve()],
    to_zigbee: [local::tz_water_valve()],

    extend: [tuya::base(#{ force_time_updates: true, time_start: "1970" })],
});
