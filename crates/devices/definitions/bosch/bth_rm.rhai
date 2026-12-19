// Bosch BTH-RM — Room thermostat II
// Port of the zigbee-herdsman-converters definition (src/devices/bosch.ts, "BTH-RM").

import "room";

// meta.overrideHaDiscoveryPayload: the climate's modes are Bosch's operating modes
fn climate_discovery(payload) {
    if !room::is_climate(payload) { return payload; }
    payload.mode_command_topic = room::without_system_mode(payload.mode_command_topic);
    payload.mode_command_template = "{% set values = { 'auto':'schedule','heat':'manual','cool':'manual','off':'pause'} %}"
        + "{% if value == \"heat\" or value == \"cool\" %}"
        + "{\"operating_mode\": \"manual\", \"system_mode\": \"{{ value }}\"}"
        + "{% else %}"
        + "{\"operating_mode\": \"{{ values[value] if value in values.keys() else 'pause' }}\"}"
        + "{% endif %}";
    payload.mode_state_template = "{% set values = {'schedule':'auto','manual':'heat','pause':'off'} %}"
        + "{% set value = value_json.operating_mode %}"
        + "{% if value == \"manual\" %}{{ value_json.system_mode }}"
        + "{% else %}{{ values[value] if value in values.keys() else 'off' }}{% endif %}";
    payload.modes = ["off", "heat", "cool", "auto"];
    payload
}

device(#{
    zigbee_model: ["RBSH-RTH0-BAT-ZB-EU"],
    model: "BTH-RM",
    vendor: "Bosch",
    description: "Room thermostat II",
    override_ha_discovery_payload: |payload, options| climate_discovery(payload),
    ota: true,

    extend: [
        bosch::handle_zcl_version_read_request(),
        room::custom_thermostat_cluster(),
        room::custom_user_interface_cfg_cluster(),
        room::operating_mode(),
        room::rm_thermostat(false),
        room::setpoint_change_source(),
        room::humidity_reporting(),
        room::cable_sensor_mode(),
        room::cable_sensor_temperature(),
        room::window_open_mode(false),
        room::boost_heating(false),
        room::child_lock(),
        room::display_brightness(),
        room::display_switch_on_duration(),
        room::activity_led_state(),
        room::error_state(),
        battery(#{ percentage: true, percentage_reporting: false, voltage: true, voltage_reporting: true, voltage_reporting_config: false, voltage_to_percentage: #{ min: 4400, max: 6400 }, low_status: true, low_status_reporting_config: #{ min: "MIN", max: "MAX", change: () } }),
    ],
});
