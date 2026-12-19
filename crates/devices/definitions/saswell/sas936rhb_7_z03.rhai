// Saswell SAS936RHB-7-Z03 — Wireless temperature sensor
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "SAS936RHB-7-Z03").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_madl8ejv" },
    ],
    model: "SAS936RHB-7-Z03",
    vendor: "Saswell",
    description: "Wireless temperature sensor",

    exposes: [
        e::climate().with_local_temperature(access::STATE, "Current temperature measured on the device").with_setpoint("current_heating_setpoint", 5, 30, 0.5, access::STATE_SET).with_system_mode(["off", "heat"], access::STATE_SET, "Mode of this device"),
        e::binary("heating_demand", access::STATE, "ON", "OFF").with_description("Valve demand (0=off, 1=heating)"),
        e::binary("temporary_leaving", access::STATE_SET, "ON", "OFF").with_description("Temporary leaving mode (checkmark on display, disables heating)"),
        e::child_lock(),
    ],

    extend: [
        tuya::base(),
        tuya::datapoints([
            [102, "local_temperature", "divideBy10"],
            [103, "current_heating_setpoint", "divideBy10"],
            [101, "system_mode", #{
                from: |v, meta| if v == true { "heat" } else { "off" },
                to: |v, meta| v == "heat",
            }],
            [3, "heating_demand", #{
                // herdsman means the last byte of a raw datapoint too, but its `Array.isArray` is false for
                // the Buffer it gets
                from: |v, meta| if v == 1 { "ON" } else { "OFF" },
                to: |v, meta| if v == "ON" { 1 } else { 0 },
            }],
            [106, "temporary_leaving", "onOff"],
            [40, "child_lock", "lockUnlock"],
        ]),
    ],
});
