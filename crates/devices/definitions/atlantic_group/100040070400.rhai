// Atlantic Group 100040070400 — Thermor 400704 thermostat for electric underfloor heating
// Port of the zigbee-herdsman-converters definition (src/devices/atlantic.ts, "100040070400").

device(#{
    zigbee_model: ["100040070400"],
    model: "100040070400",
    vendor: "Atlantic Group",
    description: "Thermor 400704 thermostat for electric underfloor heating",
    from_zigbee: [
        // heatingState (17049) stays at heating while the mat is off, the duty cycle follows the actual heating
        #{
            cluster: "hvacThermostat",
            types: ["attributeReport", "readResponse"],
            convert: |msg, meta| if msg.data.heatingDemand == () { () } else { #{ running_state: if msg.data.heatingDemand > 0 { "heat" } else { "idle" } } },
        },
    ],
    to_zigbee: [#{ key: ["running_state"], convert_get: |key, meta| [zcl::read("hvacThermostat", ["heatingDemand"])] }],

    extend: [
        custom_cluster("hvacThermostat", 513, #{ "connectedLoad": #{ id: 17030, type: 33, manufacturer_code: 4699 }, "windowDetection": #{ id: 17034, type: 16, manufacturer_code: 4699, write: true }, "heatingDemand": #{ id: 17068, type: 32, manufacturer_code: 4699 }, "powerBoardTemperature": #{ id: 17075, type: 41, manufacturer_code: 4699 } }),
        identify(),
        thermostat(#{ local_temperature: #{  }, setpoints: #{ values: #{ "occupiedHeatingSetpoint": #{ "min": 7, "max": 28, "step": 0.5 } } }, system_mode: #{ values: ["off", "heat"] }, running_state: #{ values: ["idle", "heat"], to_zigbee: #{ skip: true }, configure: #{ skip: true } } }),
        electricity_meter(#{ cluster: "metering", power: false, energy: #{ multiplier: 1, divisor: 1000 } }),
        binary(#{ name: "window_detection", cluster: "hvacThermostat", attribute: "windowDetection", value_on: ["ON", 1], value_off: ["OFF", 0], reporting: false, entity_category: "config", description: "Stops heating when an open window is detected" }),
        numeric(#{ name: "pi_heating_demand", cluster: "hvacThermostat", attribute: "heatingDemand", access: "STATE_GET", reporting: false, unit: "%", description: "Heating duty cycle" }),
        numeric(#{ name: "connected_load", cluster: "hvacThermostat", attribute: "connectedLoad", access: "STATE_GET", reporting: false, unit: "W", entity_category: "diagnostic", description: "Power of the heating mat set at commissioning" }),
        numeric(#{ name: "device_temperature", cluster: "hvacThermostat", attribute: "powerBoardTemperature", access: "STATE_GET", reporting: false, unit: "°C", scale: 100, entity_category: "diagnostic", description: "Temperature of the power board" }),
    ],
});
