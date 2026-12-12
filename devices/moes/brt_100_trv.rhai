// Moes BRT-100-TRV — Thermostatic radiator valve
// Port of the zigbee-herdsman-converters definition (src/devices/moes.ts, "BRT-100-TRV").

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_b6wax7g0" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_qsoecqlk" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_6y7kyjga" },
    ],
    model: "BRT-100-TRV",
    vendor: "Moes",
    description: "Thermostatic radiator valve",
    white_label: [
        #{ vendor: "Sibling", model: "Powerswitch-ZK(W)", description: "Thermostatic radiator valve", fingerprint: [#{ manufacturer_name: "_TZE200_qsoecqlk" }] },
    ],

    exposes: [
        e::battery(),
        e::child_lock(),
        e::binary("eco_mode", access::STATE_SET, "ON", "OFF").with_description("ECO mode (energy saving mode)"),
        e::numeric("eco_temperature", access::STATE_SET).with_unit("°C").with_description("Eco temperature").with_value_min(5).with_value_max(35),
        e::numeric("max_temperature", access::STATE_SET).with_unit("°C").with_description("Maximum temperature").with_value_min(15).with_value_max(45),
        e::numeric("min_temperature", access::STATE_SET).with_unit("°C").with_description("Minimum temperature").with_value_min(0).with_value_max(15),
        e::binary("valve_state", access::STATE, "OPEN", "CLOSED").with_description("Valve state if open or closed"),
        e::numeric("position", access::STATE).with_unit("%").with_description("Position"),
        e::window_detection(),
        e::binary("window", access::STATE, "OPEN", "CLOSED").with_description("Window status closed or open "),
        e::climate().with_local_temperature(access::STATE, "Current temperature measured on the device").with_setpoint("current_heating_setpoint", 0, 35, 1, access::STATE_SET).with_local_temperature_calibration(-9, 9, 1, access::STATE_SET).with_system_mode(["heat"], access::STATE_SET, "Mode of this device").with_running_state(["idle", "heat"], access::STATE, "The current running state").with_preset(["programming", "manual", "temporary_manual", "holiday"], "MANUAL MODE ☝ - In this mode, the device executes manual temperature setting. When the set temperature is lower than the \"minimum temperature\", the valve is closed (forced closed). PROGRAMMING MODE ⏱ - In this mode, the device executes a preset week programming temperature time and temperature. HOLIDAY MODE ⛱ - In this mode, for example, the vacation mode is set for 10 days and the temperature is setto 15 degrees Celsius. After 10 days, the device will automatically switch to programming mode. TEMPORARY MANUAL MODE - In this mode, ☝ icon will flash. At this time, the device executes the manually set temperature and returns to the weekly programming mode in the next time period. "),
        e::text("programming_mode", access::STATE_SET).with_description("PROGRAMMING MODE ⏱ - In this mode, the device executes a preset week programming temperature time and temperature. You can set up to 4 stages of temperature every for WEEKDAY ➀➁➂➃➄,  SATURDAY ➅ and SUNDAY ➆."),
        e::binary("boost_heating", access::STATE_SET, "ON", "OFF").with_description("Boost Heating: press and hold \"+\" for 3 seconds, the device will enter the boost heating mode, and the ▷╵◁ will flash. The countdown will be displayed in the APP"),
        e::numeric("boost_heating_countdown", access::STATE).with_unit("min").with_description("Countdown in minutes").with_value_min(0).with_value_max(15),
        e::numeric("boost_heating_countdown_time_set", access::STATE_SET).with_unit("s").with_description("Boost Time Setting 0 sec - 900 sec, (default = 300 sec)").with_value_min(0).with_value_max(900).with_value_step(1),
    ],

    from_zigbee: [tuya::fz_moes_s_thermostat()],
    to_zigbee: [tuya::tz_moes_s_thermostat_current_heating_setpoint(), tuya::tz_moes_s_thermostat_child_lock(), tuya::tz_moes_s_thermostat_window_detection(), tuya::tz_moes_s_thermostat_temperature_calibration(), tuya::tz_moes_s_thermostat_boost_heating(), tuya::tz_moes_s_thermostat_boost_heating_countdown_time_set(), tuya::tz_moes_s_thermostat_eco_temperature(), tuya::tz_moes_s_thermostat_max_temperature(), tuya::tz_moes_s_thermostat_min_temperature(), tuya::tz_moes_s_thermostat_eco_mode(), tuya::tz_moes_s_thermostat_preset(), tuya::tz_moes_s_thermostat_schedule_programming(), tuya::tz_moes_s_thermostat_system_mode()],

    extend: [
        tuya::base(#{ force_time_updates: true, time_start: "1970" }),
    ],
});
