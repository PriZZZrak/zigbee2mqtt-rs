// ETOP HT-08 — Wall-mount thermostat
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "HT-08").

device(#{
    fingerprint: [
        #{ model_id: "v90ladg\u0000", manufacturer_name: "_TYST11_wv90ladg" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_wv90ladg" },
    ],
    model: "HT-08",
    vendor: "ETOP",
    description: "Wall-mount thermostat",

    exposes: [
        e::child_lock(),
        e::away_mode(),
        e::climate().with_setpoint("current_heating_setpoint", 5, 35, 0.5, access::STATE_SET).with_local_temperature(access::STATE, "Current temperature measured on the device").with_system_mode(["off", "heat", "auto"], access::STATE_SET, "Mode of this device").with_running_state(["idle", "heat"], access::STATE, "The current running state"),
    ],

    from_zigbee: [tuya::fz_weekly_schedule(#{ "max_transitions": 4, "supported_modes": [1], "first_day_dp": 101 }), tuya::fz_etop_thermostat()],
    to_zigbee: [tuya::tz_etop_thermostat_system_mode(), tuya::tz_etop_thermostat_away_mode(), tuya::tz_tuya_thermostat_child_lock(), tuya::tz_tuya_thermostat_current_heating_setpoint(), tuya::tz_weekly_schedule(#{ "max_transitions": 4, "supported_modes": [1], "first_day_dp": 101 })],

    extend: [
        tuya::base(#{ time_start: "2000" }),
    ],
});
