// Tuya HY08WE — Wall-mount thermostat
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "HY08WE").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_znzs7yaw" },
    ],
    model: "HY08WE",
    vendor: "Tuya",
    description: "Wall-mount thermostat",

    exposes: [
        e::climate().with_setpoint("current_heating_setpoint", 5, 30, 0.5, access::STATE_SET).with_local_temperature(access::STATE, "Current temperature measured on the device").with_system_mode(["off", "auto", "heat"], access::STATE_SET, "Mode of this device").with_running_state(["idle", "heat"], access::STATE, "The current running state"),
    ],

    from_zigbee: [tuya::fz_hy_thermostat()],
    to_zigbee: [tuya::tz_hy_thermostat()],

    extend: [
        tuya::base(#{ time_start: "2000" }),
    ],
});
