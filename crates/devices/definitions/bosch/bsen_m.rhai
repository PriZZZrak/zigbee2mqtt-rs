// Bosch BSEN-M — Motion detector
// Port of the zigbee-herdsman-converters definition (src/devices/bosch.ts, "BSEN-M").

import "general";

// boschBsenExtend.changedCheckinInterval(): Bosch's controller writes the interval too
fn changed_checkin_interval() {
    extend(#{ configure: [
        zcl::setup_reading("genPollCtrl", ["checkinInterval", "longPollInterval", "shortPollInterval"]),
        zcl::write("genPollCtrl", [["checkinInterval", 2160]], #{ endpoint: 1 }),
    ] })
}

// After a detection the device turns the motion detection off for 3 minutes, but the alarm
// already after 4 seconds: the occupancy is held for the time of both
fn occupancy_locked(meta) {
    let locked_until = meta.device.meta.occupancyLockTimeout;
    locked_until != () && locked_until > date_now()
}

// boschBsenExtend.tamperAndOccupancyAlarm()
fn tamper_and_occupancy_alarm() {
    extend(#{
        exposes: [
            e::binary("tamper", access::STATE, true, false)
                .with_label("Tamper state")
                .with_description("Indicates whether the device is tampered")
                .with_category("diagnostic"),
            e::binary("occupancy", access::STATE, true, false)
                .with_label("Occupancy state")
                .with_description("Indicates whether the device detected any motion in the surroundings"),
        ],
        from_zigbee: [#{
            cluster: "ssIasZone", types: ["commandStatusChangeNotification", "attributeReport", "readResponse"],
            convert: |msg, meta| {
                let status = general::zone_status(msg);
                if status == () { return (); }
                let payload = #{ tamper: (status & 0x04) > 0 };
                if !occupancy_locked(meta) { payload.occupancy = (status & 0x01) > 0; }
                payload
            },
        }],
        responders: [#{
            cluster: "ssIasZone", types: ["commandStatusChangeNotification"],
            respond: |msg, meta| {
                if ((msg.data.zonestatus ?? 0) & 0x01) == 0 || occupancy_locked(meta) { return []; }
                let delay = 184 * 1000;
                [
                    zcl::set_device_meta("occupancyLockTimeout", date_now() + delay),
                    zcl::timer("boschOccupancyLock", delay, zcl::publish_state(#{ occupancy: false })),
                ]
            },
        }],
        // The timer doesn't survive a restart: the state is read instead
        on_event: [#{
            events: ["start"],
            actions: |event, meta| {
                let locked_until = meta.device.meta.occupancyLockTimeout;
                if locked_until == () { return []; }
                let read = zcl::read("ssIasZone", ["zoneStatus"], #{ endpoint: 1 });
                let remaining = locked_until - date_now();
                if remaining > 0 { [zcl::timer("boschOccupancyLock", remaining, read)] } else { [read] }
            },
        }],
        configure: [zcl::setup_binding("ssIasZone"), zcl::setup_reading("ssIasZone", ["zoneStatus"])],
    })
}

// boschBsenExtend.sensitivityLevel(): the switch on the back
fn sensitivity_level() {
    let lookup = [["pet_immunity", 0xb8], ["sneak_by_guard", 0xb0], ["unknown", 0x00]];
    extend(#{
        exposes: [e::enum_("sensitivity_level", access::STATE_GET, general::keys(lookup))
            .with_description("Specifies the selected sensitivity level on the back of the device (either 'pet immunity' or 'sneak-by guard').")
            .with_category("diagnostic")],
        from_zigbee: [#{
            cluster: "ssIasZone", types: ["attributeReport", "readResponse"],
            convert: |msg, meta| if msg.data.currentZoneSensitivityLevel == () { #{} } else {
                #{ sensitivity_level: get_from_lookup_by_value(msg.data.currentZoneSensitivityLevel, lookup, "unknown") }
            },
        }],
        to_zigbee: [#{
            key: ["sensitivity_level"],
            convert_get: |key, meta| zcl::read("ssIasZone", ["currentZoneSensitivityLevel"]),
        }],
        configure: [
            zcl::setup_binding("ssIasZone"),
            zcl::setup_reading("ssIasZone", ["numZoneSensitivityLevelsSupported", "currentZoneSensitivityLevel"]),
            // Bosch's controller writes it too, as the default was too low
            zcl::write("ssIasZone", [["currentZoneSensitivityLevel", 176]], #{ endpoint: 1 }),
        ],
    })
}

// boschBsenExtend.testMode()
fn test_mode() {
    general::test_mode(#{
        description: "Activates the test mode. In this mode, the device blinks on every detected motion without any wait time in between to verify the installation. Please keep in mind that it can take up to 45 seconds for the test mode to be activated.",
        sensitivity_level: 0x80,
    })
}

device(#{
    zigbee_model: ["RFPR-ZB-SH-EU"],
    model: "BSEN-M",
    vendor: "Bosch",
    description: "Motion detector",

    extend: [
        changed_checkin_interval(),
        tamper_and_occupancy_alarm(),
        battery(#{ percentage: false, percentage_reporting: false, voltage: true, voltage_reporting: true, voltage_to_percentage: #{ min: 2500, max: 3000 }, low_status: true, low_status_reporting_config: #{ min: "MIN", max: "MAX", change: () } }),
        sensitivity_level(),
        test_mode(),
        illuminance(#{ reporting: #{ min: "1_SECOND", max: 600, change: 3522 } }),
        temperature(#{ reporting: #{ min: "5_MINUTES", max: "MAX", change: 100 } }),
    ],
});
