// boschThermostatExtend (herdsman's src/lib/bosch.ts): what the radiator thermostat BTH-RA and the
// room thermostats BTH-RM and BTH-RM230Z share

import "general";

// customThermostatCluster()
fn custom_thermostat_cluster() {
    custom_cluster("hvacThermostat", 0x0201, #{
        operatingMode: general::bosch_attribute(0x4007, "enum8", 0xff),
        heatingDemand: general::bosch_attribute(0x4020, "enum8", 0xff),
        valveAdaptStatus: general::bosch_attribute(0x4022, "enum8", 0xff),
        humidityAlarmLed: general::bosch_attribute(0x4023, "enum8", 0xff),
        unknownAttribute0: general::bosch_attribute(0x4025, "enum8", 0xff),
        remoteTemperature: general::bosch_attribute(0x4040, "int16", ()) + #{ min: -32768 },
        unknownAttribute1: general::bosch_attribute(0x4041, "enum8", 0xff),
        windowOpenMode: general::bosch_attribute(0x4042, "enum8", 0xff),
        boostHeating: general::bosch_attribute(0x4043, "enum8", 0xff),
        cableSensorTemperature: general::bosch_attribute(0x4052, "int16", ()) + #{ min: -32768 },
        valveType: general::bosch_attribute(0x4060, "enum8", 0xff),
        unknownAttribute2: general::bosch_attribute(0x4061, "enum8", 0xff),
        cableSensorMode: general::bosch_attribute(0x4062, "enum8", 0xff),
        heaterType: general::bosch_attribute(0x4063, "enum8", 0xff),
        errorState: general::bosch_attribute(0x5000, "bitmap8", ()),
        automaticValveAdapt: general::bosch_attribute(0x5010, "enum8", 0xff),
    }, #{ commands: #{ calibrateValve: #{ id: 0x41, parameters: [] } } })
}

// customUserInterfaceCfgCluster()
fn custom_user_interface_cfg_cluster() {
    custom_cluster("hvacUserInterfaceCfg", 0x0204, #{
        displayOrientation: general::bosch_attribute(0x400b, "uint8", 0xff),
        activityLed: general::bosch_attribute(0x4033, "enum8", 0xff),
        displayedTemperature: general::bosch_attribute(0x4039, "enum8", 0xff),
        displaySwitchOnDuration: general::bosch_attribute(0x403a, "enum8", 0xff),
        displayBrightness: general::bosch_attribute(0x403b, "enum8", 0xff),
    })
}

// operatingMode()
fn operating_mode() {
    enum_lookup(#{ name: "operating_mode", cluster: "hvacThermostat", attribute: "operatingMode", description: "Bosch-specific operating mode", lookup: [["schedule", 0], ["manual", 1], ["pause", 5]], reporting: #{ min: "MIN", max: "MAX", change: () }, entity_category: "config" })
}

// setpointChangeSource()
fn setpoint_change_source() {
    enum_lookup(#{ name: "setpoint_change_source", cluster: "hvacThermostat", attribute: "setpointChangeSource", description: "Source of the current setpoint temperature", lookup: [["manual", 0], ["schedule", 1], ["externally", 2]], access: "STATE_GET", reporting: #{ min: "MIN", max: "MAX", change: () }, entity_category: "diagnostic" })
}

// humidity()
fn humidity_reporting() {
    humidity(#{ reporting: #{ min: "1_MINUTE", max: "1_HOUR", change: 100 } })
}

// cableSensorMode()
fn cable_sensor_mode() {
    enum_lookup(#{ name: "cable_sensor_mode", cluster: "hvacThermostat", attribute: "cableSensorMode", description: "Select a configuration for the sensor connection. If you select \"with_regulation\", the measured temperature on the cable sensor is used by the heating/cooling algorithm instead of the local temperature.", lookup: [["not_used", 0], ["cable_sensor_without_regulation", 176], ["cable_sensor_with_regulation", 177]], reporting: false, entity_category: "config" })
}

// cableSensorTemperature()
fn cable_sensor_temperature() {
    numeric(#{ name: "cable_sensor_temperature", cluster: "hvacThermostat", attribute: "cableSensorTemperature", description: "Measured temperature value on the cable sensor (if enabled)", unit: "°C", scale: 100, reporting: #{ min: 30, max: "MAX", change: 20 }, access: "STATE_GET" })
}

// childLock()
fn child_lock() {
    binary(#{ name: "child_lock", cluster: "hvacUserInterfaceCfg", attribute: "keypadLockout", description: "Enables/disables physical input on the thermostat", value_on: ["LOCK", 1], value_off: ["UNLOCK", 0], reporting: #{ min: "MIN", max: "MAX", change: () } })
}

// displayBrightness()
fn display_brightness() {
    numeric(#{ name: "display_brightness", cluster: "hvacUserInterfaceCfg", attribute: "displayBrightness", description: "Sets brightness of the display", value_min: 0, value_max: 100, value_step: 10, unit: "%", scale: 0.1, reporting: false, entity_category: "config" })
}

// displaySwitchOnDuration()
fn display_switch_on_duration() {
    numeric(#{ name: "display_switch_on_duration", cluster: "hvacUserInterfaceCfg", attribute: "displaySwitchOnDuration", label: "Display switch-on duration", description: "Sets the time before the display is automatically switched off", value_min: 5, value_max: 30, unit: "s", reporting: false, entity_category: "config" })
}

// activityLedState()
fn activity_led_state() {
    enum_lookup(#{ name: "activity_led", cluster: "hvacUserInterfaceCfg", attribute: "activityLed", label: "Activity LED state", description: "Determines the state of the little dot on the display next to the heating/cooling symbol", lookup: [["off", 0], ["auto", 1], ["on", 2]], reporting: false, entity_category: "config" })
}

// `args?.enableReporting ? {min: "MIN", max: "MAX", change: null} : false`
fn report_changes(enabled) {
    if enabled { #{ min: "MIN", max: "MAX", change: () } } else { false }
}

// windowOpenMode({enableReporting})
fn window_open_mode(reporting) {
    binary(#{ name: "window_detection", cluster: "hvacThermostat", attribute: "windowOpenMode", description: "Activates the window open mode, where the thermostat disables any heating/cooling to prevent unnecessary energy consumption. Please keep in mind that the device itself does not detect any open windows!", value_on: ["ON", 1], value_off: ["OFF", 0], reporting: report_changes(reporting) })
}

// boostHeating({enableReporting})
fn boost_heating(reporting) {
    let lookup = [["OFF", 0], ["ON", 1]];
    extend(#{
        exposes: [e::binary("boost_heating", access::ALL, "ON", "OFF")
            .with_label("Activate boost heating")
            .with_description("Activate boost heating (opens TRV for 5 minutes)")],
        from_zigbee: [#{
            cluster: "hvacThermostat", types: ["attributeReport", "readResponse"],
            convert: |msg, meta| if msg.data.boostHeating == () { #{} } else {
                #{ boost_heating: get_from_lookup_by_value(msg.data.boostHeating, lookup) }
            },
        }],
        to_zigbee: [#{
            key: ["boost_heating"],
            convert_set: |key, value, meta| {
                if value == "ON" {
                    if "system_mode" in meta.state && meta.state.system_mode != "heat" {
                        throw "Boost heating is only possible when system mode is set to 'heat'!";
                    }
                    if "heater_type" in meta.state && meta.state.heater_type != "radiator" {
                        throw "Boost heating is only possible when heater type is set to 'radiator'!";
                    }
                }
                #{ actions: [zcl::write("hvacThermostat", [["boostHeating", get_from_lookup(value, lookup)]])], state: #{ boost_heating: value } }
            },
            convert_get: |key, meta| zcl::read("hvacThermostat", ["boostHeating"]),
        }],
        configure: [zcl::setup_reporting(#{ cluster: "hvacThermostat", attribute: "boostHeating", config: report_changes(reporting), access: "ALL" })],
    })
}

// errorState({enableReporting: true}): `ok`, or the numbers of the errors (`E01 - E04`)
fn error_state() {
    extend(#{
        exposes: [e::text("error_state", access::STATE_GET)
            .with_description("Indicates whether the device encounters any errors or not")
            .with_category("diagnostic")],
        from_zigbee: [#{
            cluster: "hvacThermostat", types: ["attributeReport", "readResponse"],
            convert: |msg, meta| {
                let bits = msg.data.errorState;
                if bits == () { return #{}; }
                let errors = [];
                for i in 0..8 { if ((bits >> i) & 1) != 0 { errors.push(`E0${i + 1}`); } }
                #{ error_state: if bits == 0 { "ok" } else { join(errors, " - ") } }
            },
        }],
        to_zigbee: [#{ key: ["error_state"], convert_get: |key, meta| zcl::read("hvacThermostat", ["errorState"]) }],
        configure: [zcl::setup_reporting(#{ cluster: "hvacThermostat", attribute: "errorState", config: report_changes(true), access: "STATE_GET" })],
    })
}

// rmThermostat({weeklySchedule})
fn rm_thermostat(weekly_schedule) {
    let args = #{
        local_temperature: #{ configure: #{ reporting: #{ min: "1_MINUTE", max: "1_HOUR", change: 10 } } },
        local_temperature_calibration: #{ values: #{ min: -5, max: 5, step: 0.1 }, configure: #{ reporting: false } },
        setpoints: #{
            values: [["occupiedHeatingSetpoint", #{ min: 5, max: 30, step: 0.5 }], ["occupiedCoolingSetpoint", #{ min: 5, max: 30, step: 0.5 }]],
            configure: #{ reporting: #{ min: "10_SECONDS", max: "MAX", change: 50 } },
        },
        system_mode: #{ values: ["off", "heat", "cool"], configure: #{ reporting: report_changes(true) } },
        running_state: #{ values: ["idle", "heat", "cool"], configure: #{ reporting: report_changes(true) } },
        ctrl_seqe_of_oper: #{ values: ["cooling_only", "heating_only"], configure: #{ reporting: report_changes(true) } },
    };
    if !weekly_schedule { return thermostat(args); }
    args.weekly_schedule = #{ values: ["heat"] };
    without_exposes(thermostat(args))
}

// The climate expose of `rmThermostat({weeklySchedule: true})`, whose schedule addWeeklyScheduleExpose()
// describes with the keys the converter publishes and takes
fn climate_with_weekly_schedule() {
    let days = e::composite("day", "dayofweek", access::SET)
        .with_feature(e::enum_("day", access::SET, ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "away_or_vacation"]));
    let time = e::composite("time", "transition_time", access::SET)
        .with_feature(e::numeric("hour", access::SET))
        .with_feature(e::numeric("minute", access::SET))
        .with_description("Trigger transition X minutes after 00:00.");
    let transition = e::composite("transition", "transition", access::SET)
        .with_feature(time)
        .with_feature(e::numeric("heat_setpoint", access::SET).with_label("Heat setpoint").with_description("Target heat setpoint"));
    let schedule = e::composite("schedule", "weekly_schedule", access::ALL)
        .with_feature(e::list("dayofweek", access::SET, days)
            .with_label("Day of week").with_length_min(1).with_length_max(8).with_description("Days on which the schedule will be active."))
        .with_feature(e::list("transitions", access::SET, transition).with_length_min(1).with_length_max(10));
    extend(#{ exposes: [e::climate()
        .with_local_temperature()
        .with_local_temperature_calibration(-5, 5, 0.1)
        .with_setpoint("occupied_heating_setpoint", 5, 30, 0.5)
        .with_setpoint("occupied_cooling_setpoint", 5, 30, 0.5)
        .with_system_mode(["off", "heat", "cool"])
        .with_running_state(["idle", "heat", "cool"])
        .with_control_sequence_of_operation(["cooling_only", "heating_only"])
        .with_feature(schedule)] })
}

// For meta.overrideHaDiscoveryPayload: the climate's discovery, its topic without the key
fn is_climate(payload) {
    (payload.mode_command_topic ?? "").ends_with("/system_mode")
}

fn without_system_mode(topic) {
    topic.sub_string(0, topic.len() - "/system_mode".len())
}
