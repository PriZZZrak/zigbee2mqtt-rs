// Alecto SMART-HEAT10 — Radiator valve with thermostat
// Port of the zigbee-herdsman-converters definition (src/devices/alecto.ts, "SMART-HEAT10").

device(#{
    fingerprint: [
        #{ model_id: "daqwrsj\u0000", manufacturer_name: "_TYST11_8daqwrsj" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_8daqwrsj" },
    ],
    model: "SMART-HEAT10",
    vendor: "Alecto",
    description: "Radiator valve with thermostat",

    exposes: [
        e::child_lock(),
        e::window_detection(),
        e::battery(),
        e::climate().with_setpoint("current_heating_setpoint", 5, 30, 0.5, access::STATE_SET).with_local_temperature(access::STATE, "Current temperature measured on the device").with_system_mode(["off", "auto", "heat"], access::STATE_SET, "Mode of this device"),
    ],

    from_zigbee: [tuya::fz_tuya_thermostat(#{ "presets": #{ "0": "away", "1": "schedule", "2": "manual", "3": "comfort", "4": "eco", "5": "boost", "6": "complex" }, "preset_to_system_mode": #{ "0": "off", "1": "auto", "2": "heat" } })],
    to_zigbee: [tuya::tz_tuya_thermostat_child_lock(), tuya::tz_siterwell_thermostat_window_detection(), tuya::tz_tuya_thermostat_current_heating_setpoint(), tuya::tz_tuya_thermostat_system_mode(#{ "system_modes": #{ "0": "off", "1": "auto", "2": "heat" } })],
});
