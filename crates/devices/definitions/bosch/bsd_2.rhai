// Bosch BSD-2 — Smoke alarm II
// Port of the zigbee-herdsman-converters definition (src/devices/bosch.ts, "BSD-2").

import "general";

// boschSmokeAlarmExtend.enforceDefaultSensitivityLevel(): once, as herdsman once let users change
// the level of a device that should save lives
fn enforce_default_sensitivity_level() {
    extend(#{ on_event: [#{
        events: ["start"],
        actions: |event, meta| if meta.device.meta.enforceDefaultSensitivityLevelApplied == true { [] } else {
            [zcl::attempt([
                zcl::write("ssIasZone", [["currentZoneSensitivityLevel", 0]], #{ endpoint: 1 }),
                zcl::set_device_meta("enforceDefaultSensitivityLevelApplied", true),
            ])]
        },
    }] })
}

const ALARM_MODES = [["smoke", 0x00], ["burglar", 0x01]];
// herdsman keeps one timer for all BSD-2 (`globalStore.putValue("boschSmokeAlarm", "alarmTimer", ..)`)
const TIMER = "boschSmokeAlarm_alarmTimer";

// sendAlarmControlMessage(): broadcasts are sent twice, for the sleepy devices
fn send_alarm_control(broadcast, mode, timeout) {
    let payload = #{ alarmMode: mode, alarmTimeout: timeout };
    if !broadcast { return [zcl::command("ssIasZone", "alarmControl", payload, general::manufacturer_options())]; }
    let send = zcl::command_broadcast(255, 0xffff, "ssIasZone", "alarmControl", payload, general::manufacturer_options());
    [send, zcl::wait(4000), send, zcl::wait(4000)]
}

fn set_alarm_control(value, meta) {
    let actions = [];
    let broadcast = true;
    try {
        broadcast = get_from_lookup(meta.state.broadcast_alarms, [["OFF", false], ["ON", true]]);
    } catch {
        actions.push(zcl::publish_state(#{ broadcast_alarms: "ON" }));
    }
    assert_string(value, "alarm_control");
    validate_value(value, ["off", "smoke", "burglar"]);
    if meta.is_group { throw "Not an endpoint"; }
    actions.push(zcl::cancel_timers_of_all(global::TIMER));
    if value == "off" {
        let modes = switch meta.state.alarm_control { "smoke" => [0], "burglar" => [1], _ => [0, 1] };
        for mode in modes { actions += send_alarm_control(broadcast, mode, 0); }
    } else {
        let mode = get_from_lookup(value, global::ALARM_MODES);
        let timeout = 0xf0;
        actions += send_alarm_control(broadcast, mode, timeout);
        // the alarm is prolonged once, a minute before it would end
        actions.push(zcl::timer(global::TIMER, (timeout - 60) * 1000, zcl::attempt(send_alarm_control(broadcast, mode, timeout))));
    }
    #{ actions: actions, state: #{ alarm_control: value } }
}

// boschSmokeAlarmExtend.alarmControl()
fn alarm_control() {
    extend(#{
        exposes: [
            e::enum_("alarm_control", access::ALL, ["off", "smoke", "burglar"])
                .with_description("Manually controls the alarm siren of the device. Set to 'smoke' or 'burglar' to activate the respective alarm, or 'off' to deactivate it.")
                .with_homeassistant(#{ type: "siren" }),
            e::binary("broadcast_alarms", access::ALL, "ON", "OFF")
                .with_label("Broadcast alarms")
                .with_description("Broadcast manual alarm state changes to all BSD-2 devices on the network. Please keep in mind that a detected smoke alarm is not being transmitted automatically to other devices. To achieve that, you must set up an automation, e.g., in Home Assistant.")
                .with_category("config")
                .with_homeassistant(#{ icon: "mdi:broadcast" }),
        ],
        from_zigbee: [#{
            cluster: "ssIasZone", types: ["commandStatusChangeNotification", "attributeReport", "readResponse"],
            convert: |msg, meta| {
                let status = general::zone_status(msg);
                if status == () { return (); }
                // mutually exclusive on the device; should both be set, the smoke alarm goes first
                #{ alarm_control: if (status & 0x02) > 0 { "smoke" } else if (status & 0x80) > 0 { "burglar" } else { "off" } }
            },
        }],
        to_zigbee: [#{
            key: ["alarm_control", "broadcast_alarms"],
            convert_set: |key, value, meta| if key == "alarm_control" { set_alarm_control(value, meta) } else {
                #{ state: #{ broadcast_alarms: value } }
            },
            convert_get: |key, meta| {
                if key == "alarm_control" { return zcl::read("ssIasZone", ["zoneStatus"]); }
                if "broadcast_alarms" in meta.state { [] } else { zcl::publish_state(#{ broadcast_alarms: "ON" }) }
            },
        }],
    })
}

// boschSmokeAlarmExtend.testMode()
fn test_mode() {
    general::test_mode(#{
        description: "Check the function of the smoke alarm. Pay attention to the alarm sound and the flashing of the alarm LED. Please keep in mind that it can take up to 10 seconds for the test mode to be activated.",
        sensitivity_level: 0x00,
        default_timeout: 5,
        zone_status_bit: 10,
    })
}

// meta.overrideHaDiscoveryPayload: the siren's fields of the `alarm_control` enum, whose type is
// overridden with `with_homeassistant`
fn siren_discovery(payload) {
    if !(payload.command_topic ?? "").ends_with("/alarm_control") { return payload; }
    payload.remove("options");
    payload.remove("value_template");
    payload.available_tones = ["smoke", "burglar"];
    payload.support_duration = false;
    payload.support_volume_set = false;
    payload.command_template = "{% if value == \"OFF\" %}off{% elif tone == \"smoke\" or tone == \"burglar\" %}{{ tone }}{% else %}smoke{% endif %}";
    payload.command_off_template = "off";
    payload.state_value_template = "{% if value_json.alarm_control == \"smoke\" %}{{ {\"state\": \"ON\", \"tone\": \"smoke\"} | to_json }}"
        + "{% elif value_json.alarm_control == \"burglar\" %}{{ {\"state\": \"ON\", \"tone\": \"burglar\"} | to_json }}"
        + "{% else %}{{ {\"state\": \"OFF\", \"tone\": \"smoke\"} | to_json }}{% endif %}";
    payload
}

device(#{
    zigbee_model: ["RBSH-SD-ZB-EU"],
    model: "BSD-2",
    vendor: "Bosch",
    description: "Smoke alarm II",
    override_ha_discovery_payload: |payload, options| siren_discovery(payload),

    extend: [
        enforce_default_sensitivity_level(),
        custom_cluster("ssIasZone", 1280, #{ "unknownAttribute1": #{ id: 36609, type: 32, manufacturer_code: 4617, write: true, max: 255 }, "unknownAttribute2": #{ id: 36614, type: 32, manufacturer_code: 4617, write: true, max: 255 } }, #{ commands: #{ "alarmControl": #{ id: 128, parameters: [#{ "name": "alarmMode", "type": 48, "max": 255 }, #{ "name": "alarmTimeout", "type": 32, "max": 255 }] } } }),
        ias_zone_alarm(#{ zone_type: "smoke", zone_attributes: ["alarm_1"], manufacturer_zone_attributes: [#{ bit: 11, name: "smoke_alarm_silenced", value_on: true, value_off: false, description: "Indicates whether an smoke alarm was silenced on the device itself for 10 minutes. Please keep in mind that the smoke detection is being disabled during that time period as well.", entity_category: "diagnostic" }, #{ bit: 8, name: "button_pushed", value_on: true, value_off: false, description: "Indicates whether the button on the device is being pushed for at least 3 seconds (e.g., to trigger a test alarm or silence a smoke alarm)", entity_category: "diagnostic" }] }),
        alarm_control(),
        test_mode(),
        general::battery_with_percentage_reporting(#{ min: "MIN", max: "MAX", change: 1 }),
    ],
});
