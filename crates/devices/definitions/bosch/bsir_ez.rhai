// Bosch BSIR-EZ — Outdoor siren
// Port of the zigbee-herdsman-converters definition (src/devices/bosch.ts, "BSIR-EZ").

import "general";

// boschOutdoorSirenExtend.alarmControl()
fn alarm_control() {
    extend(#{
        exposes: [
            e::enum_("trigger_alarm", access::SET, ["trigger"])
                .with_label("Trigger alarm").with_description("Trigger an alarm on the device").with_category("config"),
            e::enum_("stop_alarm", access::SET, ["stop"])
                .with_label("Stop alarm")
                .with_description("Stop an active alarm on the device. Please keep in mind that the alarm stops automatically after the configured duration for the light and siren is expired.")
                .with_category("config"),
        ],
        to_zigbee: [#{
            key: ["trigger_alarm", "stop_alarm"],
            convert_set: |key, value, meta| zcl::command("ssIasWd", "alarmControl",
                #{ data: if key == "trigger_alarm" { 0x07 } else { 0x00 } }, general::manufacturer_options()),
        }],
        configure: [zcl::bind("ssIasWd", #{ endpoint: 1 })],
    })
}

// `ssIasZone.acknowledgeStatusChange`; a failure is only logged
fn acknowledge(data) {
    zcl::optional(zcl::command("ssIasZone", "acknowledgeStatusChange", #{ data: data }, general::manufacturer_options() + #{ endpoint: 1 }))
}

// boschOutdoorSirenExtend.iasZoneStatus(): tamper and power outage (alarm 2) are acknowledged
fn ias_zone_status() {
    extend(#{
        exposes: [
            e::binary("external_trigger", access::STATE, true, false)
                .with_label("External trigger state")
                .with_description("Indicates whether an external alarm via the 'TRIGGER_IN' connectors on the back of the device is being received. Please keep in mind that the device automatically activates/deactivates an alarm in that case."),
            e::binary("tamper", access::STATE, true, false)
                .with_label("Tamper state")
                .with_description("Indicates whether the device is tampered")
                .with_category("diagnostic"),
            e::binary("power_outage", access::STATE, "outage_detected", "power_ok")
                .with_label("Power outage state")
                .with_description("Indicates the configured primary power source experiences a power outage. This only works when using ac or dc power.")
                .with_category("diagnostic"),
        ],
        from_zigbee: [#{
            cluster: "ssIasZone", types: ["commandStatusChangeNotification"],
            convert: |msg, meta| {
                if already_processed(msg, meta) { return (); }
                let status = msg.data.zonestatus;
                #{
                    external_trigger: (status & 0x01) > 0,
                    tamper: (status & 0x04) > 0,
                    power_outage: if (status & 0x02) > 0 { "outage_detected" } else { "power_ok" },
                }
            },
        }],
        responders: [#{
            cluster: "ssIasZone", types: ["commandStatusChangeNotification"],
            respond: |msg, meta| {
                // a key of its own: the converter has marked the message already
                if already_processed(msg, meta, msg.tsn, `${meta.device.ieee_address}_acknowledge`) { return []; }
                let status = msg.data.zonestatus;
                let actions = [];
                if (status & 0x04) > 0 { actions.push(acknowledge(0x02)); }
                if (status & 0x02) > 0 { actions.push(acknowledge(0x04)); }
                actions
            },
        }],
        configure: [zcl::read("ssIasZone", ["zoneStatus"], #{ endpoint: 1 })],
    })
}

// boschOutdoorSirenExtend.solarPanelVoltage()
fn solar_panel_voltage() {
    extend(#{
        exposes: [e::numeric("solar_panel_voltage", access::STATE)
            .with_description("Current voltage level received from the integrated solar panel")
            .with_unit("volt").with_category("diagnostic")],
        from_zigbee: [#{
            cluster: "genPowerCfg", types: ["attributeReport", "readResponse"],
            convert: |msg, meta| {
                if already_processed(msg, meta) || msg.data.solarPanelVoltage == () { return (); }
                #{ solar_panel_voltage: msg.data.solarPanelVoltage / 10.0 }
            },
        }],
        configure: [zcl::report("genPowerCfg", "solarPanelVoltage", 300, 65000, 1, #{ endpoint: 1 })],
    })
}

device(#{
    zigbee_model: ["RBSH-OS-ZB-EU"],
    model: "BSIR-EZ",
    vendor: "Bosch",
    description: "Outdoor siren",
    ota: true,

    extend: [
        custom_cluster("genPowerCfg", 1, #{ "solarPanelVoltage": #{ id: 40960, type: 33, manufacturer_code: 4617, write: true, max: 65535 }, "unknownAttribute": #{ id: 40961, type: 32, manufacturer_code: 4617, write: true, max: 255 }, "primaryPowerSource": #{ id: 40962, type: 32, manufacturer_code: 4617, write: true, max: 255 } }),
        custom_cluster("ssIasZone", 1280, #{ "currentPowerSource": #{ id: 40961, type: 32, manufacturer_code: 4617, write: true, max: 255 } }, #{ commands: #{ "acknowledgeStatusChange": #{ id: 243, parameters: [#{ "name": "data", "type": 32, "max": 255 }] } } }),
        custom_cluster("ssIasWd", 1282, #{ "sirenDuration": #{ id: 40960, type: 32, manufacturer_code: 4617, write: true, max: 255 }, "alarmMode": #{ id: 40961, type: 32, manufacturer_code: 4617, write: true, max: 255 }, "sirenVolume": #{ id: 40962, type: 32, manufacturer_code: 4617, write: true, max: 255 }, "sirenDelay": #{ id: 40963, type: 33, manufacturer_code: 4617, write: true, max: 65535 }, "lightDelay": #{ id: 40964, type: 33, manufacturer_code: 4617, write: true, max: 65535 }, "lightDuration": #{ id: 40965, type: 32, manufacturer_code: 4617, write: true, max: 255 }, "deviceState": #{ id: 40966, type: 32, manufacturer_code: 4617, write: true, max: 255 } }, #{ commands: #{ "alarmControl": #{ id: 240, parameters: [#{ "name": "data", "type": 32, "max": 255 }] } } }),
        enum_lookup(#{ name: "device_state", cluster: "ssIasWd", attribute: "deviceState", description: "Current state of the siren and light. Please keep in mind that these activate after the specified delay time (except when using an external alarm trigger).", lookup: [["siren_active_from_external_trigger", 5], ["light_active_from_external_trigger", 6], ["siren_and_light_active_from_external_trigger", 7], ["siren_active", 9], ["light_active", 10], ["siren_and_light_active", 11], ["idle", 0]], access: "STATE_GET" }),
        alarm_control(),
        ias_zone_status(),
        enum_lookup(#{ name: "alarm_mode", cluster: "ssIasWd", attribute: "alarmMode", description: "Select if you only want a visual warning, an acoustic warning or both", lookup: [["only_light", 0], ["only_siren", 1], ["siren_and_light", 2]], entity_category: "config" }),
        enum_lookup(#{ name: "siren_volume", cluster: "ssIasWd", attribute: "sirenVolume", description: "Volume of the siren", lookup: [["reduced", 1], ["medium", 2], ["loud", 3]], entity_category: "config" }),
        numeric(#{ name: "siren_duration", cluster: "ssIasWd", attribute: "sirenDuration", description: "Duration of the alarm siren", value_min: 1, value_max: 15, value_step: 1, unit: "min", entity_category: "config" }),
        numeric(#{ name: "light_duration", cluster: "ssIasWd", attribute: "lightDuration", description: "Duration of the alarm light", value_min: 1, value_max: 15, value_step: 1, unit: "min", entity_category: "config" }),
        numeric(#{ name: "siren_delay", cluster: "ssIasWd", attribute: "sirenDelay", description: "Delay of the siren activation after an alarm is being triggered", value_min: 0, value_max: 180, value_step: 1, unit: "sec", entity_category: "config" }),
        numeric(#{ name: "light_delay", cluster: "ssIasWd", attribute: "lightDelay", description: "Delay of the light activation after an alarm is being triggered", value_min: 0, value_max: 180, value_step: 1, unit: "sec", entity_category: "config" }),
        enum_lookup(#{ name: "primary_power_source", cluster: "genPowerCfg", attribute: "primaryPowerSource", description: "Select which power source you want to use. Note: The battery is always being used as backup source.", lookup: [["solar_panel", 0], ["ac_power_supply", 1], ["dc_power_supply", 2]], reporting: #{ min: "MIN", max: "MAX", change: 1 }, entity_category: "config" }),
        enum_lookup(#{ name: "current_power_source", cluster: "ssIasZone", attribute: "currentPowerSource", description: "Currently used power source for device operation", lookup: [["battery", 0], ["solar_panel", 1], ["ac_power", 2], ["dc_power", 3]], reporting: #{ min: "MIN", max: "MAX", change: 1 }, access: "STATE_GET", entity_category: "diagnostic" }),
        solar_panel_voltage(),
        general::battery_with_percentage_reporting(#{ min: "MIN", max: "MAX", change: 1 }),
    ],
});
