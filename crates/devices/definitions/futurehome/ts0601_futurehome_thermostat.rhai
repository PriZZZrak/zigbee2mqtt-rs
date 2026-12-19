// Futurehome TS0601_futurehome_thermostat — Thermostat
// Port of the zigbee-herdsman-converters definition (src/devices/futurehome.ts, "TS0601_futurehome_thermostat").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_e5hpkc6d" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_4hbx5cvx" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_e5hpkc6d" },
    ],
    model: "TS0601_futurehome_thermostat",
    vendor: "Futurehome",
    description: "Thermostat",
    white_label: [
        #{ vendor: "Futurehome", model: "Co020", description: "Smart thermostat", fingerprint: [#{ manufacturer_name: "_TZE200_e5hpkc6d" }] },
    ],

    exposes: [
        e::climate().with_system_mode(["off", "heat"], access::STATE_SET, "Whether the thermostat is turned on or off").with_preset(["user", "home", "away", "auto"], "Mode of this device (similar to system_mode)").with_local_temperature(access::STATE, "Current temperature measured on the device").with_local_temperature_calibration(-9, 9, 1, access::STATE_SET).with_running_state(["idle", "heat"], access::STATE, "The current running state").with_setpoint("current_heating_setpoint", 5, 35, 1, access::STATE_SET),
        e::enum_("sensor", access::STATE_SET, ["air_sensor", "floor_sensor", "max_guard"]).with_description("Max guard. Floor sensor must be installed. The thermostat will regulate according to the room sensor, but interrupt heating if the floor sensor exceeds the maximum guard temperature. Standard is 27°C\n\nThere is also a maximum guard when the thermostat is set to floor sensor. The thermostat regulates according to the floor sensor, but will interrupt heating if the floor sensor exceeds the maximum guard temperature. Standard is 27°C.").with_category("config"),
        e::numeric("local_temperature_floor", access::STATE).with_unit("°C").with_description("Current temperature measured on the external sensor (floor)").with_value_step(1),
        e::child_lock(),
        e::window_detection(),
        e::energy(),
        e::numeric("hysteresis", access::STATE_SET).with_unit("°C").with_description("The offset from the target temperature in which the temperature has to change for the heating state to change. This is to prevent erratically turning on/off when the temperature is close to the target.").with_value_min(1).with_value_max(9).with_value_step(1),
        e::numeric("max_temperature_protection", access::STATE_SET).with_unit("°C").with_description("Max guarding temperature").with_value_min(20).with_value_max(95).with_value_step(1),
    ],

    extend: [
        tuya::base(#{ time_start: "2000" }),
        tuya::datapoints([
            [1, "system_mode", #{ lookup: #{ "off": false, "heat": true } }],
            [2, "preset", #{ lookup: #{ "user": tuya::enum_(0), "home": tuya::enum_(1), "away": tuya::enum_(2), "auto": tuya::enum_(3) } }],
            [16, "current_heating_setpoint", "raw"],
            [24, "local_temperature", "raw"],
            [28, "local_temperature_calibration", "raw"],
            [30, "child_lock", "lockUnlock"],
            [101, "local_temperature_floor", "raw"],
            [102, "sensor", #{ lookup: #{ "air_sensor": tuya::enum_(0), "floor_sensor": tuya::enum_(1), "max_guard": tuya::enum_(2) } }],
            [103, "hysteresis", "raw"],
            [104, "running_state", #{ lookup: #{ "idle": false, "heat": true } }],
            [106, "window_detection", "onOff"],
            [107, "max_temperature_protection", "raw"],
            [123, "energy", #{ from: |v, meta| plausible_energy(v, meta) }],
        ]),
    ],

    // herdsman keeps the last plausible reading in the device's meta
    responders: [#{
        cluster: "manuSpecificTuya",
        types: ["commandDataResponse", "commandDataReport", "commandActiveStatusReport", "commandActiveStatusReportAlt"],
        respond: |msg, meta| {
            let actions = [];
            for entry in msg.data.dpValues {
                if entry.dp == 123 {
                    actions.push(zcl::set_device_meta("energy", plausible_energy(tuya::dp_value(entry), meta)));
                }
            }
            actions
        },
    }],
});

// The energy in kWh. An erroneous reading, less than the previous one and not a reset to 0, is
// ignored.
fn plausible_energy(v, meta) {
    let last = meta.device.meta.energy;
    if last == () { last = 0; }
    let energy = v / 100.0;
    if energy < last && energy != 0.0 { last } else { energy }
}
