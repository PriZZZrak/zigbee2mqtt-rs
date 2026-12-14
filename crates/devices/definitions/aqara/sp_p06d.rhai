// Aqara SP-P06D — Outdoor power plug H2 EU (RGB)
// Port of the zigbee-herdsman-converters definition (src/devices/lumi.ts, "lumi.plug.aeu007").

device(#{
    zigbee_model: ["lumi.plug.aeu007"],
    model: "SP-P06D",
    vendor: "Aqara",
    description: "Outdoor power plug H2 EU (RGB)",
    ota: true,

    extend: [
        lumi::manu_specific_cluster(),
        lumi::indicator_light(),
        lumi::zigbee_ota(),
        lumi::on_off(#{ device_temperature: false }),
        lumi::power_on_behavior(),
        electricity_meter(#{ cluster: "electrical", power: #{ divisor: 1, multiplier: 1 }, voltage: false, current: false }),
        lumi::electricity_meter(#{ voltage: false }),
        lumi::overload_protection(),
        lumi::flip_indicator_light(),
        lumi::child_lock(),
        binary(#{ name: "charging_protection", cluster: "manuSpecificLumi", attribute: #{ id: 0x0202, type: 0x10 }, value_on: ["ON", 1], value_off: ["OFF", 0], description: "Turn off the plug if the power is below 3W for half an hour", access: access::ALL, manufacturer_code: lumi::MANUFACTURER_CODE }),
        enum_lookup(#{ name: "led_color_mode", cluster: "manuSpecificLumi", attribute: #{ id: 0x02df, type: 0x20 }, lookup: [["fixed", 0], ["power", 1], ["daily_energy", 2], ["monthly_energy", 3]], description: "Indicator light colour: fixed, or a gradient by current power, daily or monthly energy", access: access::ALL, entity_category: "config", manufacturer_code: lumi::MANUFACTURER_CODE }),
        numeric(#{ name: "led_max_power", cluster: "manuSpecificLumi", attribute: #{ id: 0x02e0, type: 0x39 }, value_min: 0, value_max: 3840, unit: "W", description: "Power at the top of the indicator colour gradient", access: access::ALL, entity_category: "config", manufacturer_code: lumi::MANUFACTURER_CODE }),
        numeric(#{ name: "led_max_energy", cluster: "manuSpecificLumi", attribute: #{ id: 0x02e1, type: 0x39 }, value_min: 0, value_max: 10000, unit: "kWh", description: "Daily or monthly energy at the top of the indicator colour gradient", access: access::ALL, entity_category: "config", manufacturer_code: lumi::MANUFACTURER_CODE }),
        identify(),
    ],
});
