// Salus Controls SQ610NH — Quantum hardwired thermostat
// Port of the zigbee-herdsman-converters definition (src/devices/salus_controls.ts, "SQ610NH").
// The iT600 protocol (sync, records, writes) is in base/it600.rhai.

import "it600";

device(#{
    zigbee_model: ["SQ610NH"],
    model: "SQ610NH",
    vendor: "Salus Controls",
    description: "Quantum hardwired thermostat",
    ota: true,

    extend: [
        it600::gateway_basic(),
        it600::cluster(),
        it600::time_sync(0x20, 9),
        force_power_source("Mains (single phase)"),
    ],
    from_zigbee: [it600::fz_status()],
    to_zigbee: [it600::tz_system_mode(), it600::tz_setpoint(), it600::tz_child_lock(), it600::tz_wiring_centre_zones()],
    exposes: it600::thermostat_exposes(false),
});
