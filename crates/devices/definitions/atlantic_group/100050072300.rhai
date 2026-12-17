// Atlantic Group 100050072300 — Sauter Kartala connected radiator horizontal 1000W
// Port of the zigbee-herdsman-converters definition (src/devices/atlantic.ts, "100050072300").

device(#{
    zigbee_model: ["100050072300"],
    model: "100050072300",
    vendor: "Atlantic Group",
    description: "Sauter Kartala connected radiator horizontal 1000W",
    from_zigbee: [
        #{
            cluster: "hvacThermostat",
            types: ["attributeReport", "readResponse"],
            convert: |msg, meta| if msg.data.heatingDemand == () { () } else { #{ running_state: if msg.data.heatingDemand > 0 { "heat" } else { "idle" } } },
        },
    ],
    to_zigbee: [#{ key: ["running_state"], convert_get: |key, meta| [zcl::read("hvacThermostat", ["heatingDemand"])] }],

    extend: [
        custom_cluster("hvacThermostat", 513, #{ "windowDetection": #{ id: 17034, type: 16, manufacturer_code: 4699, write: true }, "windowOpen": #{ id: 17048, type: 16, manufacturer_code: 4699 }, "effectiveHeatingSetpoint": #{ id: 17067, type: 41, manufacturer_code: 4699 }, "heatingDemand": #{ id: 17068, type: 32, manufacturer_code: 4699 }, "internalTemperature": #{ id: 17076, type: 41, manufacturer_code: 4699 } }),
        identify(),
        thermostat(#{ local_temperature: #{  }, setpoints: #{ values: #{ "occupiedHeatingSetpoint": #{ "min": 7, "max": 28, "step": 0.5 } } }, system_mode: #{ values: ["off", "heat"] }, running_state: #{ values: ["idle", "heat"], to_zigbee: #{ skip: true }, configure: #{ skip: true } } }),
        occupancy(),
        electricity_meter(#{ power: #{ cluster: "electrical", multiplier: 1, divisor: 1 }, energy: #{ multiplier: 1, divisor: 1000, max: "1_HOUR" }, voltage: false, current: false }),
        binary(#{ name: "window_detection", cluster: "hvacThermostat", attribute: "windowDetection", value_on: ["ON", 1], value_off: ["OFF", 0], reporting: false, entity_category: "config", description: "Stops heating when an open window is detected" }),
        binary(#{ name: "window_open", cluster: "hvacThermostat", attribute: "windowOpen", access: "STATE", value_on: [true, 1], value_off: [false, 0], description: "Open window detected" }),
        numeric(#{ name: "pi_heating_demand", cluster: "hvacThermostat", attribute: "heatingDemand", access: "STATE", unit: "%", description: "Heating duty cycle" }),
        numeric(#{ name: "effective_heating_setpoint", cluster: "hvacThermostat", attribute: "effectiveHeatingSetpoint", access: "STATE", unit: "°C", scale: 100, description: "Setpoint actually applied by the radiator (7 °C while a window is open)" }),
        numeric(#{ name: "internal_temperature", cluster: "hvacThermostat", attribute: "internalTemperature", access: "STATE", unit: "°C", scale: 100, entity_category: "diagnostic", description: "Internal temperature of the radiator" }),
        enum_lookup(#{ name: "keypad_lockout", cluster: "hvacUserInterfaceCfg", attribute: "keypadLockout", lookup: [["unlocked", 0], ["partial", 1], ["settings_locked", 2], ["full", 5]], description: "Restricted access, can only be changed over Zigbee: partial = some settings disabled, settings_locked = only temperature adjustable, full = everything locked" }),
    ],
});
