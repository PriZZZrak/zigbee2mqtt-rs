// Bosch BSP-FD — Smart plug compact [+M]
// Port of the zigbee-herdsman-converters definition (src/devices/bosch.ts, "BSP-FD").

import "general";

fn energy_saving_attributes() {
    #{ energy_saving_mode_enabled: "energySavingModeEnabled", energy_saving_mode_threshold: "energySavingModeThreshold", energy_saving_mode_timer: "energySavingModeTimer" }
}

// boschSmartPlugExtend.energySavingMode()
fn energy_saving_mode() {
    let cluster_name = "boschEnergyDevice";
    let on_off_lookup = [["ON", 1], ["OFF", 0]];
    extend(#{
        exposes: [
            e::binary("energy_saving_mode_enabled", access::ALL, "ON", "OFF")
                .with_label("Enable energy-saving mode")
                .with_description("Here you can enable/disable the energy-saving mode")
                .with_category("config"),
            e::numeric("energy_saving_mode_threshold", access::ALL)
                .with_label("Energy-saving threshold")
                .with_description("Here you can set the threshold for the energy-saving mode. If the consumption falls below the set value (and the timer has been met), the smart plug will be turned off.")
                .with_unit("watt").with_value_min(1).with_value_max(50).with_value_step(1)
                .with_category("config"),
            e::numeric("energy_saving_mode_timer", access::ALL)
                .with_label("Energy-saving timer")
                .with_description("Here you can set the time the threshold has to be met before the smart plug is turned off")
                .with_unit("seconds").with_value_min(1).with_value_max(1800).with_value_step(1)
                .with_category("config"),
        ],
        from_zigbee: [#{
            cluster: cluster_name, types: ["attributeReport", "readResponse"],
            convert: |msg, meta| {
                let result = #{};
                let data = msg.data;
                if data.energySavingModeEnabled != () { result.energy_saving_mode_enabled = get_from_lookup_by_value(data.energySavingModeEnabled, on_off_lookup); }
                if data.energySavingModeThreshold != () { result.energy_saving_mode_threshold = data.energySavingModeThreshold / 10.0; }
                if data.energySavingModeTimer != () { result.energy_saving_mode_timer = data.energySavingModeTimer; }
                result
            },
        }],
        to_zigbee: [#{
            key: ["energy_saving_mode_enabled", "energy_saving_mode_threshold", "energy_saving_mode_timer"],
            convert_set: |key, value, meta| {
                let raw = switch key {
                    "energy_saving_mode_enabled" => get_from_lookup(value, on_off_lookup),
                    "energy_saving_mode_threshold" => to_number(value) * 10,
                    _ => to_number(value),
                };
                let state = #{};
                state[key] = value;
                #{ actions: [zcl::write(cluster_name, [[energy_saving_attributes()[key], raw]])], state: state }
            },
            convert_get: |key, meta| zcl::read(cluster_name, [energy_saving_attributes()[key]]),
        }],
        configure: [
            zcl::setup_binding(cluster_name),
            zcl::setup_reading(cluster_name, ["energySavingModeEnabled", "energySavingModeThreshold", "energySavingModeTimer"]),
        ],
    })
}

device(#{
    zigbee_model: ["RBSH-SP2-ZB-EU"],
    model: "BSP-FD",
    vendor: "Bosch",
    description: "Smart plug compact [+M]",

    extend: [
        bosch::handle_zcl_version_read_request(),
        general::custom_metering_cluster(),
        custom_cluster("boschEnergyDevice", 64672, #{ "autoOffEnabled": #{ id: 6, type: 16, write: true }, "autoOffTime": #{ id: 7, type: 33, write: true, max: 65535 }, "ledBrightness": #{ id: 44, type: 32, write: true, max: 255 }, "energySavingModeEnabled": #{ id: 45, type: 16, write: true }, "energySavingModeThreshold": #{ id: 46, type: 33, write: true, max: 65535 }, "energySavingModeTimer": #{ id: 47, type: 35, write: true, max: 4294967295 } }, #{ manufacturer_code: 4617 }),
        on_off(#{ power_on_behavior: true, configure_reporting: true }),
        general::auto_off(),
        numeric(#{ name: "led_brightness", cluster: "boschEnergyDevice", attribute: "ledBrightness", label: "LED brightness", description: "Here you can adjust the LED brightness", value_min: 0, value_max: 100, value_step: 1, unit: "%", entity_category: "config" }),
        energy_saving_mode(),
        electricity_meter(#{ voltage: false, current: false, power: #{ change: 1 }, energy: #{ change: 1 }, produced_energy: true }),
        general::reset_energy_meters(),
    ],
});
