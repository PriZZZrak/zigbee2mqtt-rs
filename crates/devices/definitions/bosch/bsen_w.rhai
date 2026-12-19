// Bosch BSEN-W — Water alarm (formerly known as BWA-1)
// Port of the zigbee-herdsman-converters definition (src/devices/bosch.ts, "BSEN-W").

import "general";

// boschWaterAlarmExtend.changedSensitivityLevel(): Bosch's controller writes the level too, as the
// default was too high
fn changed_sensitivity_level() {
    extend(#{ configure: [
        zcl::setup_binding("ssIasZone"),
        zcl::setup_reading("ssIasZone", ["numZoneSensitivityLevelsSupported", "currentZoneSensitivityLevel"]),
        zcl::write("ssIasZone", [["currentZoneSensitivityLevel", 5]], #{ endpoint: 1 }),
    ] })
}

// boschWaterAlarmExtend.muteAlarmControl()
fn mute_alarm_control() {
    extend(#{
        exposes: [e::binary("water_leak_alarm_control", access::ALL, "MUTED", "UNMUTED")
            .with_label("Mute water leak alarm")
            .with_description("In case of an water leak, you can mute and unmute the audible alarm here")],
        from_zigbee: [
            // muteAlarmControlResponse: muted 0, error 1, no change 2, unmuted 3
            #{
                cluster: "boschWaterAlarm", types: ["raw"],
                convert: |msg, meta| {
                    if msg.data.raw.byte(4) == 1 && msg.data.raw.byte(5) == 1 {
                        log_error(`Alarm on device '${meta.device.ieee_address}' could not be muted right now (e.g., no active alarm)!`);
                    }
                },
            },
            #{
                cluster: "ssIasZone", types: ["commandStatusChangeNotification", "attributeReport", "readResponse"],
                convert: |msg, meta| {
                    let status = general::zone_status(msg);
                    if status == () { return (); }
                    #{ water_leak_alarm_control: if (status & 0x02) > 0 { "MUTED" } else { "UNMUTED" } }
                },
            },
        ],
        to_zigbee: [#{
            key: ["water_leak_alarm_control"],
            convert_set: |key, value, meta| zcl::command("boschWaterAlarm", "muteAlarmControl",
                #{ data: if value == "UNMUTED" { 0 } else { 1 } }, general::manufacturer_options()),
            convert_get: |key, meta| zcl::read("ssIasZone", ["zoneStatus"]),
        }],
        configure: [zcl::setup_binding("ssIasZone"), zcl::setup_reading("ssIasZone", ["zoneStatus"])],
    })
}

// boschWaterAlarmExtend.testMode()
fn test_mode() {
    general::test_mode(#{
        description: "Activates the test mode. In this mode, the device acts like it would when detecting any water to verify the installation. Please keep in mind that it can take up to 10 seconds for the test mode to be activated.",
        sensitivity_level: 0x00,
        default_timeout: 3,
    })
}

device(#{
    zigbee_model: ["RBSH-WS-ZB-EU"],
    model: "BSEN-W",
    vendor: "Bosch",
    description: "Water alarm (formerly known as BWA-1)",
    ota: true,

    extend: [
        changed_sensitivity_level(),
        custom_cluster("boschWaterAlarm", 64684, #{ "alarmOnMotion": #{ id: 3, type: 16, write: true } }, #{ manufacturer_code: 4617, commands: #{ "muteAlarmControl": #{ id: 0, parameters: [#{ "name": "data", "type": 32, "max": 255 }] }, "muteAlarmControlResponse": #{ id: 1, parameters: [#{ "name": "data", "type": 48, "max": 255 }] } } }),
        bosch::handle_renamed_custom_cluster("boschSpecific", "boschWaterAlarm"),
        ias_zone_alarm(#{ zone_type: "water_leak", zone_attributes: ["alarm_1", "tamper"] }),
        mute_alarm_control(),
        binary(#{ name: "alarm_on_motion", cluster: "boschWaterAlarm", attribute: "alarmOnMotion", description: "If your water alarm is moved, an acoustic signal sounds", value_on: ["ON", 1], value_off: ["OFF", 0], entity_category: "config" }),
        test_mode(),
        general::battery_with_percentage_and_low_status(),
    ],
});
