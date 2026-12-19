// Bosch BTH-RA — Radiator thermostat II
// Port of the zigbee-herdsman-converters definition (src/devices/bosch.ts, "BTH-RA").

import "general";
import "room";

// boschThermostatExtend.raThermostat(): the running state and the heating demand come from
// Bosch's `heatingDemand`
fn ra_thermostat() {
    thermostat(#{
        local_temperature: #{
            values: #{ description: "Temperature used by the heating algorithm. This is the temperature measured on the device (by default) or the remote temperature (if set within the last 30 min)." },
            configure: #{ reporting: #{ min: "1_MINUTE", max: "1_HOUR", change: 10 } },
        },
        local_temperature_calibration: #{ values: #{ min: -5, max: 5, step: 0.1 }, configure: #{ reporting: false } },
        setpoints: #{
            values: #{ occupiedHeatingSetpoint: #{ min: 5, max: 30, step: 0.5 } },
            configure: #{ reporting: #{ min: "10_SECONDS", max: "MAX", change: 50 } },
        },
        system_mode: #{ values: ["heat"], configure: #{ reporting: false } },
        running_state: #{ values: ["idle", "heat"], to_zigbee: #{ skip: true }, configure: #{ reporting: false } },
        pi_heating_demand: #{ values: access::ALL, to_zigbee: #{ skip: true }, configure: #{ skip: true } },
    })
}

// boschThermostatExtend.customRunningState()
fn custom_running_state() {
    extend(#{
        from_zigbee: [#{
            cluster: "hvacThermostat", types: ["attributeReport", "readResponse"],
            convert: |msg, meta| if msg.data.heatingDemand == () { #{} } else {
                #{ running_state: if msg.data.heatingDemand > 0 { "heat" } else { "idle" } }
            },
        }],
        to_zigbee: [#{ key: ["running_state"], convert_get: |key, meta| zcl::read("hvacThermostat", ["heatingDemand"]) }],
    })
}

// boschThermostatExtend.customHeatingDemand(), whose expose is the climate's
fn custom_heating_demand() {
    without_exposes(numeric(#{ name: "pi_heating_demand", cluster: "hvacThermostat", attribute: "heatingDemand", label: "PI heating demand", description: "Position of the valve (= demanded heat) where 0% is fully closed and 100% is fully open", unit: "%", value_min: 0, value_max: 100, access: "ALL", reporting: #{ min: "MIN", max: "MAX", change: () } }))
}

const ADAPT_STATUS = [["none", 0], ["ready_to_calibrate", 1], ["calibration_in_progress", 2], ["error", 3], ["success", 4]];

fn can_calibrate(state) {
    switch state.valve_adapt_status { "ready_to_calibrate" | "error" => true, _ => false }
}

fn calibrate_valve(opts) {
    zcl::command("hvacThermostat", "calibrateValve", #{}, general::manufacturer_options() + opts)
}

// boschThermostatExtend.valveAdaptation()
fn valve_adaptation() {
    let types = ["attributeReport", "readResponse"];
    extend(#{
        exposes: [
            e::enum_("valve_adapt_status", access::STATE_GET, general::keys(global::ADAPT_STATUS))
                .with_label("Valve adaptation status")
                .with_description("Specifies the current status of the valve adaptation")
                .with_category("diagnostic"),
            e::binary("automatic_valve_adapt", access::STATE_GET, true, false)
                .with_label("Automatic valve adaptation requested")
                .with_description("Specifies if an automatic valve adaptation is being requested by the thermostat (for example after a successful firmware upgrade). If this is the case, the valve adaptation will be automatically started as soon as the adaptation status is 'ready_to_calibrate' or 'error'.")
                .with_category("diagnostic"),
            e::enum_("valve_adapt_process", access::SET, ["adapt"])
                .with_label("Trigger adaptation process")
                .with_description("Trigger the valve adaptation process. Only possible when the adaptation status is 'ready_to_calibrate' or 'error'.")
                .with_category("config"),
        ],
        from_zigbee: [#{
            cluster: "hvacThermostat", types: types,
            convert: |msg, meta| {
                let result = #{};
                if msg.data.valveAdaptStatus != () { result.valve_adapt_status = get_from_lookup_by_value(msg.data.valveAdaptStatus, global::ADAPT_STATUS); }
                if msg.data.automaticValveAdapt != () { result.automatic_valve_adapt = js_truthy(msg.data.automaticValveAdapt); }
                result
            },
        }],
        // herdsman decides from the state before this message
        responders: [#{
            cluster: "hvacThermostat", types: types,
            respond: |msg, meta| {
                if msg.data.valveAdaptStatus == () || meta.state.automatic_valve_adapt != true || !can_calibrate(meta.state) { return []; }
                [calibrate_valve(#{ endpoint: msg.endpoint })]
            },
        }],
        to_zigbee: [#{
            key: ["valve_adapt_status", "automatic_valve_adapt", "valve_adapt_process"],
            convert_set: |key, value, meta| {
                if key != "valve_adapt_process" { return []; }
                if !can_calibrate(meta.state) { throw "Valve adaptation process not possible right now!"; }
                calibrate_valve(#{})
            },
            convert_get: |key, meta| switch key {
                "valve_adapt_status" => zcl::read("hvacThermostat", ["valveAdaptStatus"]),
                "automatic_valve_adapt" => zcl::read("hvacThermostat", ["automaticValveAdapt"]),
                _ => [],
            },
        }],
        configure: [
            zcl::setup_reporting(#{ cluster: "hvacThermostat", attribute: "valveAdaptStatus", config: #{ min: "MIN", max: "MAX", change: () }, access: "STATE_GET" }),
            zcl::setup_reading("hvacThermostat", ["automaticValveAdapt"]),
        ],
    })
}

// meta.overrideHaDiscoveryPayload: the climate's modes are Bosch's operating modes
fn climate_discovery(payload) {
    if !room::is_climate(payload) { return payload; }
    payload.mode_command_topic = room::without_system_mode(payload.mode_command_topic);
    payload.mode_command_template = "{% set values = { 'auto':'schedule','heat':'manual','off':'pause'} %}"
        + "{\"operating_mode\": \"{{ values[value] if value in values.keys() else 'pause' }}\"}";
    payload.mode_state_template = "{% set values = {'schedule':'auto','manual':'heat','pause':'off'} %}"
        + "{% set value = value_json.operating_mode %}{{ values[value] if value in values.keys() else 'off' }}";
    payload.modes = ["off", "heat", "auto"];
    payload
}

device(#{
    zigbee_model: ["RBSH-TRV0-ZB-EU", "RBSH-TRV1-ZB-EU"],
    model: "BTH-RA",
    vendor: "Bosch",
    description: "Radiator thermostat II",
    override_ha_discovery_payload: |payload, options| climate_discovery(payload),
    ota: true,

    extend: [
        room::custom_thermostat_cluster(),
        room::custom_user_interface_cfg_cluster(),
        ra_thermostat(),
        custom_running_state(),
        custom_heating_demand(),
        room::setpoint_change_source(),
        room::operating_mode(),
        room::window_open_mode(true),
        room::boost_heating(true),
        numeric(#{ name: "remote_temperature", cluster: "hvacThermostat", attribute: "remoteTemperature", description: "Input for remote temperature sensor. Required at least every 30 minutes to prevent fallback to the internal sensor!", value_min: 0, value_max: 35, value_step: 0.2, unit: "°C", scale: 100, reporting: false, entity_category: "config" }),
        room::child_lock(),
        room::display_brightness(),
        room::display_switch_on_duration(),
        enum_lookup(#{ name: "display_orientation", cluster: "hvacUserInterfaceCfg", attribute: "displayOrientation", description: "You can rotate the display content by 180° here. This is recommended if your thermostat is fitted vertically, for instance.", lookup: [["standard_arrangement", 0], ["rotated_by_180_degrees", 1]], reporting: false, entity_category: "config" }),
        enum_lookup(#{ name: "displayed_temperature", cluster: "hvacUserInterfaceCfg", attribute: "displayedTemperature", description: "Select which temperature should be displayed on your radiator thermostat display", lookup: [["set_temperature", 0], ["measured_temperature", 1]], reporting: false, entity_category: "config" }),
        valve_adaptation(),
        room::error_state(),
        general::battery_with_percentage_and_low_status(),
        bosch::ra_weekly_schedule(),
    ],
});
