// Moes ZM6LT1 — Smart 1-phase energy power meter with CT sensor clamp
// Port of the zigbee-herdsman-converters definition (src/devices/moes.ts, "ZM6LT1"), with the
// white label ZM7LT1 (_TZE284_y7hpvgyp). Long reports arrive in segments over the Zosung IR
// transmit cluster (base module `meter`).

import "meter";

fn table() {
    tuya::datapoints([
        [1, "energy", "divideBy100"],
        [2, "reverse_energy", "divideBy100"],
        [6, (), "phaseVariant5"],
        [10, "fault", "raw"],
        [17, (), #{ from: |v, meta| meter::alarm_settings(v, ["over_current_threshold"]) }],
        [17, "over_current_threshold", #{ to: |v, meta| meter::encode_threshold(v, meta, "over_current_threshold", 1,
            if ["_TZE28C1000000_2fnssffc", "_TZE284_2fnssffc"].contains(meta.device.manufacturer_name) { 120 } else { 63 }) },
            #{ optimistic: false }],
        [20, "clear_event", "onOff"],
        [44, "refresh_measurements", #{ to: |v, meta| { meter::press(v, "refresh_measurements"); tuya::enum_(1) } }, #{ optimistic: false }],
        [49, "ac_frequency", "divideBy100"],
        [51, (), #{ from: |v, meta| if meta.device.manufacturer_name == "_TZE284_y7hpvgyp" { #{ active_energy: v / 100.0 } } else { #{} } }],
    ])
}

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE28C1000000_2fnssffc" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_2fnssffc" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_y7hpvgyp" },
    ],
    model: "ZM6LT1",
    vendor: "Moes",
    description: "Smart 1-phase energy power meter with CT sensor clamp",
    white_label: [
        #{ vendor: "Moes", model: "ZM7LT1", description: "Single-phase energy meter with CT clamp",
           fingerprint: [#{ model_id: "TS0601", manufacturer_name: "_TZE284_y7hpvgyp" }] },
    ],
    multi_endpoint_skip: ["reverse_energy", "active_energy"],

    extend: [
        meter::zosung_ir_transmit_cluster(),
        tuya::base(#{ dp: true, query_on_configure: true, query_interval_seconds: 60 }),
        table(),
        meter::segments(table()),
    ],

    exposes: |device, options| {
        let zm7lt1 = device != () && device.manufacturer_name == "_TZE284_y7hpvgyp";
        let exposes = [
            e::energy(),
            e::voltage(),
            e::current(),
            e::power(),
            e::ac_frequency(),
            e::numeric("reverse_energy", access::STATE).with_unit("kWh").with_description("Total reverse active energy"),
            e::numeric("fault", access::STATE).with_description("Fault status"),
            e::numeric("over_current_threshold", access::STATE_SET).with_unit("A").with_value_min(1)
                .with_value_max(if zm7lt1 { 63 } else { 120 }).with_value_step(1)
                .with_description("Overcurrent alarm threshold").with_category("config"),
            e::binary("clear_event", access::STATE_SET, "ON", "OFF").with_label("Clear accumulated energy")
                .with_description("Clear accumulated energy").with_category("config"),
            meter::button("refresh_measurements", "Trigger fast measurement updates"),
        ];
        if zm7lt1 {
            exposes.push(e::numeric("active_energy", access::STATE).with_unit("kWh").with_description("Combined active energy"));
        }
        exposes
    },
});
