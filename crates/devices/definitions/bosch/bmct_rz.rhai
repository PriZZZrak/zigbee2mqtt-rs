// Bosch BMCT-RZ — Relay (potential free)
// Port of the zigbee-herdsman-converters definition (src/devices/bosch.ts, "BMCT-RZ").

import "general";
import "bmct";

// boschBmctExtend.rzDeviceModes(): the mode is the pulse length, 0 for a switch. A change resets
// what the other mode doesn't have.
fn device_mode() {
    extend(#{
        exposes: |device, options| if is_dummy_device(device) { [] } else {
            [e::enum_("device_mode", access::SET, ["switch", "pulsed"])
                .with_label("Device mode").with_description("Set the desired mode of the relay").with_category("config")]
        },
        to_zigbee: [#{
            key: ["device_mode"],
            convert_set: |key, value, meta| {
                let state = #{ device_mode: value };
                if meta.state.device_mode == value { return #{ state: state }; }
                let attributes = [["switchType", 0], ["switchMode", 0], ["childLock", 0]];
                let pulse_length = 0;
                if value != "switch" {
                    attributes = [["switchType", 5], ["switchMode", 0], ["childLock", 0], ["autoOffEnabled", 0], ["autoOffTime", 0]];
                    pulse_length = 10;
                }
                let cluster_name = "boschEnergyDevice";
                let ep = #{ endpoint: 1 };
                #{
                    actions: [
                        zcl::write(cluster_name, attributes, ep),
                        zcl::read(cluster_name, general::keys(attributes), ep),
                        zcl::write(cluster_name, [["pulseLength", pulse_length]], ep),
                        zcl::read(cluster_name, ["pulseLength"], ep),
                    ],
                    state: state,
                }
            },
        }],
    })
}

// boschBmctExtend.pulseLength({updateDeviceMode: true})
fn pulse_length() {
    let cluster_name = "boschEnergyDevice";
    extend(#{
        exposes: |device, options| {
            if is_dummy_device(device) || bmct::cached(device, "pulseLength") == 0 { return []; }
            [e::numeric("pulse_length", access::ALL)
                .with_label("Pulse length")
                .with_description("Set the desired pulse length for the relay in seconds.")
                .with_unit("s").with_value_step(0.1).with_value_min(0.5).with_value_max(20)
                .with_category("config")]
        },
        from_zigbee: [#{
            cluster: cluster_name, types: ["attributeReport", "readResponse"],
            convert: |msg, meta| if msg.data.pulseLength == () { #{} } else {
                #{ device_mode: if msg.data.pulseLength == 0 { "switch" } else { "pulsed" }, pulse_length: msg.data.pulseLength / 10.0 }
            },
        }],
        // the exposes follow the mode
        responders: [#{
            cluster: cluster_name, types: ["attributeReport", "readResponse"],
            respond: |msg, meta| {
                if msg.data.pulseLength == () { return []; }
                let current = msg.data.pulseLength / 10.0;
                if (current > 0) == ((meta.device.meta.pulseLength ?? 0) > 0) { return []; }
                [zcl::set_device_meta("pulseLength", current), zcl::exposes_changed()]
            },
        }],
        to_zigbee: [#{
            key: ["pulse_length"],
            convert_set: |key, value, meta| #{
                actions: [zcl::write(cluster_name, [["pulseLength", to_number(value) * 10]])],
                state: #{ pulse_length: value },
            },
            convert_get: |key, meta| zcl::read(cluster_name, ["pulseLength"]),
        }],
        configure: [zcl::read(cluster_name, ["pulseLength"], #{ endpoint: 1 })],
    })
}

device(#{
    zigbee_model: ["RBSH-MMR-ZB-EU"],
    model: "BMCT-RZ",
    vendor: "Bosch",
    description: "Relay (potential free)",
    ota: true,

    extend: [
        bosch::handle_zcl_version_read_request(),
        custom_cluster("boschEnergyDevice", 64672, #{ "switchType": #{ id: 1, type: 48, write: true, max: 255 }, "autoOffEnabled": #{ id: 6, type: 16, write: true }, "autoOffTime": #{ id: 7, type: 33, write: true, max: 65535 }, "childLock": #{ id: 8, type: 16, write: true }, "pulseLength": #{ id: 36, type: 33, write: true, max: 65535 }, "switchMode": #{ id: 49, type: 32, write: true, max: 255 }, "actuatorType": #{ id: 52, type: 48, write: true, max: 255 } }, #{ manufacturer_code: 4617 }),
        bosch::handle_renamed_custom_cluster("boschSpecific", "boschEnergyDevice"),
        device_mode(),
        on_off(#{ power_on_behavior: false }),
        bmct::switch_type([["button", 5], ["rocker_switch", 7], ["none", 0]]),
        bmct::report_switch_action([["button", 5], ["rocker_switch", 7], ["none", 0]]),
        bmct::switch_mode([["coupled", 0], ["decoupled", 1]], [["button", 5], ["rocker_switch", 7], ["none", 0]]),
        bmct::child_lock(),
        general::auto_off(),
        pulse_length(),
        enum_lookup(#{ name: "actuator_type", cluster: "boschEnergyDevice", attribute: "actuatorType", description: "Select the appropriate actuator type so that the connected device can be controlled correctly.", lookup: [["normally_closed", 0], ["normally_open", 1]], entity_category: "config" }),
    ],
});
