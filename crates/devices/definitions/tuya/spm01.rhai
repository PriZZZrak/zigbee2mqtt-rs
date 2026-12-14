// Tuya SPM01 — Smart energy monitor for 1P+N system
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "SPM01").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_bcusnqt8" },
    ],
    model: "SPM01",
    vendor: "Tuya",
    description: "Smart energy monitor for 1P+N system",
    ota: true,

    exposes: [
        e::voltage(),
        e::power(),
        e::current(),
        e::energy().with_description("Total forward active energy"),
        e::produced_energy().with_description("Total reverse active energy"),
        e::list("faults", access::STATE, e::enum_("fault", access::STATE, ["short_circuit", "surge", "overload", "leakage_current", "temperature", "fire", "high_power", "self_test", "over_current", "unbalance", "over_voltage", "under_voltage", "miss_phase", "outage", "magnetism", "credit", "no_balance"])).with_description("List of current faults").with_category("diagnostic"),
    ],

    extend: [
        tuya::base(),
        tuya::datapoints([
            [1, "energy", "divideBy100"],
            [2, "produced_energy", "divideBy100"],
            [6, (), "phaseVariant4"],
            [9, "faults", "circuitBreakerFaults1"],
        ]),
    ],
});
