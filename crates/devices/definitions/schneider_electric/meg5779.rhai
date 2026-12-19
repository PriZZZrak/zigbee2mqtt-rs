// Schneider Electric MEG5779 — Merten Connected Room Temperature Controller
// Port of the zigbee-herdsman-converters definition (src/devices/schneider_electric.ts, "MEG5779").

import "thermostat";

device(#{
    zigbee_model: ["MEG5779"],
    model: "MEG5779",
    vendor: "Schneider Electric",
    description: "Merten Connected Room Temperature Controller",
    ota: true,

    from_zigbee: [
        #{ cluster: "hvacThermostat", types: ["attributeReport", "readResponse"],
           convert: |msg, meta| {
               if "pIHeatingDemand" in msg.data { return #{ running_state: if js_number(msg.data.pIHeatingDemand) > 0 { "heat" } else { "idle" } }; }
               if "pICoolingDemand" in msg.data { return #{ running_state: if js_number(msg.data.pICoolingDemand) > 0 { "cool" } else { "idle" } }; }
           } },
    ],

    extend: [
        thermostat(#{ setpoints: #{ values: [["occupiedHeatingSetpoint", #{ "min": 4, "max": 30, "step": 0.5 }], ["unoccupiedHeatingSetpoint", #{ "min": 4, "max": 30, "step": 0.5 }], ["occupiedCoolingSetpoint", #{ "min": 4, "max": 30, "step": 0.5 }], ["unoccupiedCoolingSetpoint", #{ "min": 4, "max": 30, "step": 0.5 }]] }, setpoints_limit: [["maxHeatSetpointLimit", #{ "min": 4, "max": 30, "step": 0.5 }], ["minHeatSetpointLimit", #{ "min": 4, "max": 30, "step": 0.5 }], ["maxCoolSetpointLimit", #{ "min": 4, "max": 30, "step": 0.5 }], ["minCoolSetpointLimit", #{ "min": 4, "max": 30, "step": 0.5 }]], system_mode: #{ values: ["off", "heat", "cool"] }, running_state: #{ values: ["idle", "heat", "cool"], to_zigbee: #{ skip: true }, configure: #{ skip: true } }, pi_heating_demand: #{ values: 7 } }),
        custom_cluster("hvacUserInterfaceCfg", 516, #{ "displayBrightnessActive": #{ id: 57344, type: 32, manufacturer_code: 4190, write: true, min: 0, max: 100 }, "displayBrightnessInactive": #{ id: 57345, type: 32, manufacturer_code: 4190, write: true, min: 0, max: 100 }, "displayActiveTimeout": #{ id: 57346, type: 33, manufacturer_code: 4190, write: true, min: 5, max: 600 } }),
        numeric(#{ name: "display_brightness_active", cluster: "hvacUserInterfaceCfg", attribute: "displayBrightnessActive", description: "Sets brightness of the temperature display during active state", entity_category: "config", unit: "%", value_min: 0, value_max: 100, value_step: 1, manufacturer_code: 4190 }),
        numeric(#{ name: "display_brightness_inactive", cluster: "hvacUserInterfaceCfg", attribute: "displayBrightnessInactive", description: "Sets brightness of the temperature display during inactive state", entity_category: "config", unit: "%", value_min: 0, value_max: 100, value_step: 1, manufacturer_code: 4190 }),
        numeric(#{ name: "display_active_timeout", cluster: "hvacUserInterfaceCfg", attribute: "displayActiveTimeout", description: "Sets timeout of the temperature display active state", entity_category: "config", unit: "seconds", value_min: 5, value_max: 600, value_step: 5, manufacturer_code: 4190 }),
        enum_lookup(#{ name: "temperature_display_mode", lookup: [["celsius", 0], ["fahrenheit", 1]], cluster: "hvacUserInterfaceCfg", attribute: "tempDisplayMode", description: "The unit of the temperature displayed on the device screen." }),
        enum_lookup(#{ name: "keypadLockout", lookup: [["unlock", 0], ["lock1", 1]], cluster: "hvacUserInterfaceCfg", attribute: "keypadLockout", description: "Enables/disables physical input on the device." }),
        thermostat::custom_thermostat_cluster(),
        enum_lookup(#{ name: "thermostat_application", cluster: "hvacThermostat", attribute: "thermostatApplication", description: "This is used to specify what the Thermostat is regulating. 'Occupied Space' - heating where the room temperature is used as the control value, 'Floor' - Floor warming applications where the temperature of the floor itself is regulated.", entity_category: "config", lookup: [["Occupied Space", 0], ["Floor", 1], ["Not known", 255]], manufacturer_code: 4190 }),
        enum_lookup(#{ name: "heating_fuel", cluster: "hvacThermostat", attribute: "heatingFuel", description: "Type of fuel used for heating.", entity_category: "config", lookup: [["electricity", 0], ["gas", 1], ["oil", 2], ["solid_fuel", 3], ["solar", 4], ["community_heating", 5], ["heat_pump", 6], ["not_specified", 255]], manufacturer_code: 4190 }),
        enum_lookup(#{ name: "heat_transfer_medium", cluster: "hvacThermostat", attribute: "heatTransferMedium", description: "Medium used to transfer heat.", entity_category: "config", lookup: [["nothing", 0], ["hydronic", 1], ["air", 2]], manufacturer_code: 4190 }),
        enum_lookup(#{ name: "heating_emitter", cluster: "hvacThermostat", attribute: "heatingEmitter", description: "This is used to specify the heat emitter.", entity_category: "config", lookup: [["None", 0], ["Radiator", 1], ["Fan Assisted Radiator", 2], ["Radiant Panel", 3], ["Floor", 4], ["Not specified", 255]], manufacturer_code: 4190 }),
        binary(#{ name: "window_open", value_on: [true, 1], value_off: [false, 0], cluster: "hvacThermostat", attribute: "wiserSmartOpenWindowDetectionStatus", description: "Indicates if the built-in open window detection is active (heating is suspended)", access: "STATE_GET", entity_category: "diagnostic", manufacturer_code: 4190 }),
    ],
});
