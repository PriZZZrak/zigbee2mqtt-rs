// Bosch BTH-RM230Z — Room thermostat II 230V
// Port of the zigbee-herdsman-converters definition (src/devices/bosch.ts, "BTH-RM230Z").

import "room";

fn relay() {
    on_off(#{ description: "The state of the relay controlling the connected heating/cooling device", power_on_behavior: false, configure_reporting: false })
}

// The endpoint of the relay, () without one
fn relay_endpoint(device) {
    for ep in device.endpoints { if 6 in ep.input_clusters { return ep.id; } }
}

// boschThermostatExtend.relayState(): nothing on a device without the relay's cluster
fn relay_state() {
    extend(#{
        exposes: |device, options| if is_dummy_device(device) || relay_endpoint(device) != () {
            [e::switch_("The state of the relay controlling the connected heating/cooling device")]
        } else { [] },
        configure: [zcl::computed(|meta| {
            let ep = relay_endpoint(meta.device);
            if ep == () { return []; }
            [zcl::bind("genOnOff", #{ endpoint: ep }), zcl::report("genOnOff", "onOff", 0, 65000, 1, #{ endpoint: ep })]
        })],
    })
}

// meta.overrideHaDiscoveryPayload: the climate's modes are Bosch's operating modes, the active
// ones those of the option `homeassistant_climate_modes`
fn climate_discovery(payload, options) {
    if !room::is_climate(payload) { return payload; }
    let active = switch options.homeassistant_climate_modes { "cool" => ["cool"], "heat_cool" => ["heat", "cool"], _ => ["heat"] };
    let active_modes = `{% set active_modes = ['${join(active, "','")}'] %}`;
    payload.mode_command_topic = room::without_system_mode(payload.mode_command_topic);
    payload.mode_command_template = active_modes
        + "{% set values = {'auto':'schedule','off':'pause'} %}"
        + "{% if value in active_modes %}"
        + "{\"operating_mode\": \"manual\", \"system_mode\": \"{{ value }}\"}"
        + "{% else %}"
        + "{\"operating_mode\": \"{{ values[value] if value in values.keys() else 'pause' }}\"}"
        + "{% endif %}";
    payload.mode_state_template = active_modes
        + "{% set fallback_mode = '" + active[0] + "' %}"
        + "{% set values = {'schedule':'auto','pause':'off'} %}"
        + "{% set value = value_json.operating_mode %}"
        + "{% set mode = value_json.system_mode %}"
        + "{% if value == 'manual' %}{{ mode if mode in active_modes else fallback_mode }}"
        + "{% else %}{{ values[value] if value in values.keys() else 'off' }}{% endif %}";
    payload.modes = ["off"] + active + ["auto"];
    payload
}

device(#{
    zigbee_model: ["RBSH-RTH0-ZB-EU"],
    model: "BTH-RM230Z",
    vendor: "Bosch",
    description: "Room thermostat II 230V",
    override_ha_discovery_payload: |payload, options| climate_discovery(payload, options),
    ota: true,

    options: [
        e::enum_("homeassistant_climate_modes", access::SET, ["heat", "cool", "heat_cool"]).with_label("Home Assistant climate modes").with_description("Controls which modes are exposed in Home Assistant climate discovery (default heat)."),
    ],

    extend: [
        bosch::handle_zcl_version_read_request(),
        room::custom_thermostat_cluster(),
        room::custom_user_interface_cfg_cluster(),
        without_exposes(relay()),
        relay_state(),
        room::operating_mode(),
        room::climate_with_weekly_schedule(),
        room::rm_thermostat(true),
        room::setpoint_change_source(),
        room::humidity_reporting(),
        enum_lookup(#{ name: "heater_type", cluster: "hvacThermostat", attribute: "heaterType", description: "Select the connected heater type or 'manual_control' if you like to activate the relay manually when necessary", lookup: [["underfloor_heating", 0], ["radiator", 2], ["central_heating", 1], ["manual_control", 3]], reporting: false, entity_category: "config" }),
        enum_lookup(#{ name: "valve_type", cluster: "hvacThermostat", attribute: "valveType", description: "Select the connected valve type", lookup: [["normally_closed", 0], ["normally_open", 1]], reporting: false, entity_category: "config" }),
        room::cable_sensor_mode(),
        room::cable_sensor_temperature(),
        room::window_open_mode(false),
        room::boost_heating(false),
        room::child_lock(),
        room::display_brightness(),
        room::display_switch_on_duration(),
        room::activity_led_state(),
        room::error_state(),
        binary(#{ name: "humidity_alarm_led", cluster: "hvacThermostat", attribute: "humidityAlarmLed", description: "Enables/disables the LED warning when measured humidity is outside the comfortable range (below 30% or above 70%). Only the two observed raw values (0x07 on / 0x06 off) are supported; the meaning of the other bits of this attribute is not confirmed. The attribute is present on firmware 0x03086a90 (0.3.8) as well (confirmed by reading it on an unupgraded device); seemd the Bosch app only added a UI toggle for it in 0x03096a90 (0.3.9).", value_on: ["ON", 7], value_off: ["OFF", 6], reporting: false, entity_category: "config" }),
    ],
});
