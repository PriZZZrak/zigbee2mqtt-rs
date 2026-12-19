// GIEX QT06_1 — Water irrigation valve
// Port of the zigbee-herdsman-converters definition (src/devices/giex.ts, "QT06_1").
// legacy.fz/tz.giexWaterValve: the base module local.rhai (times reported in GMT+8).

import "local";

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_sh1btabb" },
    ],
    model: "QT06_1",
    vendor: "GIEX",
    description: "Water irrigation valve",

    exposes: [
        e::battery(),
        e::binary("state", access::STATE_SET, "ON", "OFF").with_description("State"),
        e::enum_("mode", access::STATE_SET, ["duration", "capacity"]).with_description("Irrigation mode"),
        e::numeric("cycle_irrigation_num_times", access::STATE_SET).with_description("Number of cycle irrigation times, set to 0 for single cycle").with_value_min(0).with_value_max(100),
        e::text("irrigation_start_time", access::STATE).with_description("Last irrigation start time"),
        e::text("irrigation_end_time", access::STATE).with_description("Last irrigation end time"),
        e::text("last_irrigation_duration", access::STATE).with_description("Last irrigation duration"),
        e::numeric("water_consumed", access::STATE).with_unit("L").with_description("Last irrigation water consumption"),
        e::numeric("irrigation_target", access::STATE_SET).with_unit("minutes or litres").with_description("Irrigation target, duration in minutes or capacity in litres (depending on mode)").with_value_min(0).with_value_max(1440),
        e::numeric("cycle_irrigation_interval", access::STATE_SET).with_unit("min").with_description("Cycle irrigation interval").with_value_min(0).with_value_max(1440),
    ],

    from_zigbee: [
        local::fz_water_valve(),
    ],
    to_zigbee: [
        local::tz_water_valve(),
    ],

    extend: [
        tuya::base(#{ force_time_updates: true, time_start: "1970" }),
    ],
});
