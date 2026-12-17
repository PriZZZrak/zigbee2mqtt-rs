// Heatzy micro-duo — Pilot wire controller with relay, energy metering and Bluetooth OTA
// Port of the zigbee-herdsman-converters definition (src/devices/heatzy.ts, "micro-duo").

// bleOtaControl: open or close the Bluetooth OTA window on endpoint 11
fn ble_ota_control() {
    let on_off = |state| if state == 0 { "OFF" } else { "ON" };
    let endpoint = |meta| {
        if meta.device.get_endpoint(11) == () {
            throw "BLE OTA endpoint is unavailable; update the device firmware and re-interview it";
        }
        #{ endpoint: 11 }
    };
    extend(#{
        exposes: [e::binary("ble_ota", access::ALL, "ON", "OFF").with_description("Open or close the Bluetooth OTA window")],
        from_zigbee: [#{
            cluster: "heatzyBleOta",
            types: ["attributeReport", "readResponse"],
            convert: |msg, meta| if msg.data.state == () { () } else { #{ ble_ota: on_off.call(msg.data.state) } },
        }],
        to_zigbee: [#{
            key: ["ble_ota"],
            convert_set: |key, value, meta| {
                if value != "ON" && value != "OFF" { throw "ble_ota accepts only ON or OFF"; }
                let ep = endpoint.call(meta);
                let command = if value == "ON" { "startBleOta" } else { "stopBleOta" };
                #{ actions: [
                    zcl::command("heatzyBleOta", command, #{}, ep),
                    zcl::read_then(zcl::read("heatzyBleOta", ["state"], ep), |values, meta| #{ state: #{ ble_ota: on_off.call(values.state) } }),
                ] }
            },
            convert_get: |key, meta| [zcl::read("heatzyBleOta", ["state"], endpoint.call(meta))],
        }],
    })
}

device(#{
    fingerprint: [
        #{ type: "Router", manufacturer_name: "Heatzy", model_id: "micro-duo" },
    ],
    model: "micro-duo",
    vendor: "Heatzy",
    description: "Pilot wire controller with relay, energy metering and Bluetooth OTA",
    ota: true,

    extend: [
        device_endpoints(#{ endpoints: [["relay", 10], ["pilot_wire", 1], ["ble_ota", 11]] }),
        on_off(#{ endpoint_names: ["relay"], power_on_behavior: false }),
        electricity_meter(#{ endpoint_names: ["relay"], voltage: false, current: false, ac_frequency: false, power_factor: false, apparent_power: false, configure_reporting: true }),
        custom_cluster("heatzyPilotWire", 64512, #{ "mode": #{ id: 0, type: 32, write: true } }),
        enum_lookup(#{ name: "pilot_wire_mode", cluster: "heatzyPilotWire", attribute: #{ id: 0, type: 32 }, lookup: [["off", 0], ["comfort", 1], ["eco", 2], ["frost_protection", 3], ["comfort_-1", 4], ["comfort_-2", 5]], description: "Pilot wire mode", endpoint_name: "pilot_wire", reporting: #{ min: "MIN", max: "MAX", change: 1 } }),
        custom_cluster("heatzyBleOta", 64513, #{ "state": #{ id: 0, type: 32 } }, #{ commands: #{ "startBleOta": #{ id: 0, parameters: [] }, "stopBleOta": #{ id: 1, parameters: [] } } }),
        enum_lookup(#{ name: "ble_ota_status", cluster: "heatzyBleOta", attribute: #{ id: 0, type: 32 }, lookup: [["disabled", 0], ["advertising", 1], ["connected", 2], ["receiving", 3], ["verifying", 4]], description: "Current Bluetooth OTA state", endpoint_name: "ble_ota", access: "STATE_GET", reporting: #{ min: "MIN", max: "MAX", change: 1 } }),
        ble_ota_control(),
    ],
});
