// Aqara WT-A03E — Radiator thermostat W600
// Port of the zigbee-herdsman-converters definition (src/devices/lumi.ts, "WT-A03E").
// Its own extends (`lumi.w600*`) are native: `crates/devices/src/vendors/lumi/w600/`.

fn discovery(payload) {
    let topic = payload.mode_command_topic;
    if type_of(topic) == "string" && topic.ends_with("/system_mode") {
        payload.mode_state_template =
            "{% if value_json is defined and value_json.system_mode is defined and value_json.system_mode in ['off', 'heat', 'auto'] %}" +
            "{{ value_json.system_mode }}" +
            "{% else %}off{% endif %}";
        payload.preset_mode_value_template =
            "{% if value_json is defined and value_json.preset is defined and value_json.preset in ['home', 'away', 'sleep', 'vacation', 'wind_down'] %}" +
            "{{ value_json.preset }}" +
            "{% else %}none{% endif %}";
        payload.temperature_state_template =
            "{% if value_json is defined and value_json.occupied_heating_setpoint is defined and value_json.occupied_heating_setpoint is not none %}" +
            "{{ value_json.occupied_heating_setpoint }}" +
            "{% else %}None{% endif %}";
        payload.current_temperature_template =
            "{% if value_json is defined and value_json.local_temperature is defined and value_json.local_temperature is not none %}" +
            "{{ value_json.local_temperature }}" +
            "{% else %}None{% endif %}";
    }
    let template = payload.value_template;
    if type_of(template) == "string" {
        for entry in [
            ["override_active", "mdi:cursor-pointer"],
            ["schedule_upload_status", "mdi:upload-multiple"],
            ["calibrated", "mdi:tune"],
        ] {
            if template.contains("value_json." + entry[0]) { payload.icon = entry[1]; }
        }
    }
    payload
}

device(#{
    zigbee_model: ["lumi.airrtc.aeu005"],
    model: "WT-A03E",
    vendor: "Aqara",
    description: "Radiator thermostat W600",
    override_ha_discovery_payload: |payload, options| discovery(payload),
    ota: true,

    extend: [
        lumi::manu_specific_cluster(),
        custom_time_response("2000_LOCAL"),
        lumi::w600_heartbeat(),
        lumi::w600_thermostat(),
        lumi::w600_external_temp_sensor(),
        enum_lookup(#{ name: "calibrate", lookup: [["start", 1]], cluster: "manuSpecificLumi", attribute: #{ id: 624, type: 32 }, description: "Start valve calibration", access: "SET", label: "Calibrate", entity_category: "config", manufacturer_code: 4447 }),
        enum_lookup(#{ name: "calibrated", lookup: [["not_ready", 0], ["ready", 1], ["error", 2], ["in_progress", 3]], cluster: "manuSpecificLumi", attribute: #{ id: 635, type: 32 }, description: "Valve calibration state", access: "STATE_GET", label: "Calibration status", manufacturer_code: 4447 }),
        binary(#{ name: "temperature_control_abnormal_notification", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "manuSpecificLumi", attribute: #{ id: 628, type: 32 }, description: "Enable or disable reporting of abnormal temperature control status. When enabled, the valve alarm is set to true if an abnormality is detected", access: "ALL", label: "Temperature control abnormal notification", entity_category: "config", manufacturer_code: 4447 }),
        binary(#{ name: "display_flip", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "manuSpecificLumi", attribute: #{ id: 816, type: 32 }, description: "Flip the display orientation", access: "ALL", label: "Display flip", entity_category: "config", manufacturer_code: 4447 }),
        lumi::w600_schedule(),
        binary(#{ name: "window_detection", value_on: ["ON", 1], value_off: ["OFF", 0], cluster: "manuSpecificLumi", attribute: #{ id: 627, type: 32 }, description: "Enable or disable open window detection. When enabled, the window_open is set to true if an open window is detected", access: "ALL", label: "Open window detection", entity_category: "config", manufacturer_code: 4447 }),
        binary(#{ name: "child_lock", value_on: ["LOCK", 1], value_off: ["UNLOCK", 0], cluster: "manuSpecificLumi", attribute: #{ id: 631, type: 32 }, description: "Lock or unlock the physical controls on the device", access: "ALL", label: "Child lock", entity_category: "config", manufacturer_code: 4447 }),
        numeric(#{ name: "anti_freeze_temperature", value_min: 5, value_max: 15, value_step: 0.5, scale: 100, unit: "°C", cluster: "manuSpecificLumi", attribute: #{ id: 633, type: 35 }, description: "Minimum temperature limit for frost protection. Turns the thermostat on regardless of setpoint if the temperature drops below this.", entity_category: "config", manufacturer_code: 4447 }),
        lumi::w600_preset_temperature_table(),
        lumi::w600_weekly_schedule(),
        numeric(#{ name: "position", value_min: 0, value_max: 100, scale: 1, precision: 2, unit: "%", access: "STATE_GET", cluster: "manuSpecificLumi", attribute: #{ id: 864, type: 57 }, description: "Position of the valve, 100% is fully open", label: "Valve position", manufacturer_code: 4447 }),
        identify(),
        lumi::zigbee_ota(),
    ],
});
