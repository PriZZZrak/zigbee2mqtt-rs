// Salus Controls SQ610RFNH — Quantum wireless thermostat
// Port of the zigbee-herdsman-converters definition (src/devices/salus_controls.ts, "SQ610RFNH").
// The iT600 protocol (sync, records, writes) is in base/it600.rhai.

import "it600";

device(#{
    zigbee_model: ["SQ610RFNH"],
    model: "SQ610RFNH",
    vendor: "Salus Controls",
    description: "Quantum wireless thermostat",
    ota: true,

    extend: [
        it600::gateway_basic(),
        it600::cluster(),
        it600::time_sync(0x20, 9),
        force_power_source("Battery"),
    ],
    from_zigbee: [it600::fz_status()],
    to_zigbee: [it600::tz_system_mode(), it600::tz_setpoint(), it600::tz_child_lock(), it600::tz_wiring_centre_zones()],
    exposes: it600::thermostat_exposes(true),
});
