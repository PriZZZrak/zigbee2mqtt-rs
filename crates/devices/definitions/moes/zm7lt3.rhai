// Moes ZM7LT3 — Three-phase energy meter with CT clamps
// Port of the zigbee-herdsman-converters definition (src/devices/moes.ts, "ZM7LT3"). Long
// reports arrive in segments over the Zosung IR transmit cluster (base module `meter`).

import "meter";

fn table() {
    tuya::datapoints([
        [1, "energy", "divideBy100"],
        [2, "produced_energy", "divideBy100"],
        [9, "power", "raw"],
        [47, "power_reactive", "raw"],
        [48, "power_apparent", "raw"],
        [49, "ac_frequency", "divideBy100"],
        [51, "combined_energy", "divideBy100"],
        [53, "power_factor", "divideBy100"],
        [6, (), #{ from: |v, meta| meter::three_phase_data(v, 1) }],
        [7, (), #{ from: |v, meta| meter::three_phase_data(v, 2) }],
        [8, (), #{ from: |v, meta| meter::three_phase_data(v, 3) }],
        [10, "alarm_status", #{ from: |v, meta| meter::alarm_status(v) }],
        [17, (), #{ from: |v, meta| meter::alarm_settings(v) }],
        meter::threshold_entry("over_current_threshold"),
        meter::threshold_entry("over_voltage_threshold"),
        meter::threshold_entry("under_voltage_threshold"),
        [20, "clear_energy", #{ to: |v, meta| { meter::press(v, "clear_energy"); true } }, #{ optimistic: false }],
        [44, "refresh_measurements", #{ to: |v, meta| { meter::press(v, "refresh_measurements"); tuya::enum_(1) } }, #{ optimistic: false }],
    ])
}

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_cf4b5ktf" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE28C1000000_cf4b5ktf" },
    ],
    model: "ZM7LT3",
    vendor: "Moes",
    description: "Three-phase energy meter with CT clamps",

    extend: [
        meter::zosung_ir_transmit_cluster(),
        tuya::base(#{ dp: true, query_on_configure: true, query_interval_seconds: 60 }),
        table(),
        meter::segments(table()),
    ],

    exposes: [
        e::energy().with_description("Total forward active energy"),
        e::produced_energy().with_description("Total reverse active energy"),
        e::numeric("combined_energy", access::STATE).with_unit("kWh").with_description("Combined active energy"),
        e::power().with_description("Total active power"),
        e::power_reactive().with_description("Total reactive power"),
        e::power_apparent().with_description("Total apparent power"),
        e::ac_frequency().with_description("Mains frequency"),
        e::power_factor().with_description("Total power factor"),
    ] + meter::three_phase_exposes(1) + meter::three_phase_exposes(2) + meter::three_phase_exposes(3) + [
        e::text("alarm_status", access::STATE).with_description("Active alarm conditions"),
        e::numeric("over_current_threshold", access::STATE_SET).with_unit("A").with_value_min(1).with_value_max(63)
            .with_value_step(1).with_description("Overcurrent alarm threshold").with_category("config"),
        e::numeric("over_voltage_threshold", access::STATE_SET).with_unit("V").with_value_min(230).with_value_max(300)
            .with_value_step(1).with_description("Overvoltage alarm threshold").with_category("config"),
        e::numeric("under_voltage_threshold", access::STATE_SET).with_unit("V").with_value_min(90).with_value_max(190)
            .with_value_step(1).with_description("Undervoltage alarm threshold").with_category("config"),
        meter::button("clear_energy", "Clear accumulated energy"),
        meter::button("refresh_measurements", "Trigger fast measurement updates"),
    ],
});
