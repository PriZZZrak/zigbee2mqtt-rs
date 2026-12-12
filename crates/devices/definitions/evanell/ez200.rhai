// Evanell EZ200 — Thermostatic radiator valve
// Port of the zigbee-herdsman-converters definition (src/devices/evanell.ts, "EZ200").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_dmfguuli" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_rxypyjkw" },
    ],
    model: "EZ200",
    vendor: "Evanell",
    description: "Thermostatic radiator valve",

    exposes: [
        e::child_lock(),
        e::battery(),
        e::climate().with_setpoint("current_heating_setpoint", 5, 30, 0.5, access::STATE_SET).with_local_temperature(access::STATE, "Current temperature measured on the device").with_system_mode(["off", "heat", "auto"], access::STATE_SET, "Mode of this device"),
    ],

    from_zigbee: [tuya::fz_evanell_thermostat()],
    to_zigbee: [tuya::tz_evanell_thermostat_current_heating_setpoint(), tuya::tz_evanell_thermostat_system_mode(), tuya::tz_evanell_thermostat_child_lock()],

    extend: [
        tuya::base(#{ time_start: "2000", bind_basic_on_configure: true }),
    ],
});
