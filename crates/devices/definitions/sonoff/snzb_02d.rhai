// SONOFF SNZB-02D — Temperature and humidity sensor with screen
// Port of the zigbee-herdsman-converters definition (src/devices/sonoff.ts).

fn comfort(name, attribute, description, min, max, unit) {
    let args = #{
        name: name,
        cluster: "customSonoffSnzb02d",
        attribute: attribute,
        entity_category: "config",
        description: description,
        value_min: min,
        value_max: max,
        scale: 100,
        value_step: 0.1,
        unit: unit,
    };
    // herdsman-converters 26.139.0 names the temperature ones for Home Assistant
    if unit == "°C" {
        let label = if name.ends_with("_min") { "Comfort temperature min" } else { "Comfort temperature max" };
        args.homeassistant = #{ "name": label };
    }
    numeric(args)
}

device(#{
    zigbee_model: ["SNZB-02D"],
    model: "SNZB-02D",
    vendor: "SONOFF",
    description: "Temperature and humidity sensor with screen",
    ota: true,
    extend: [
        custom_cluster("customSonoffSnzb02d", 0xfc11, #{
            comfortTemperatureMax: #{ id: 0x0003, type: "int16", write: true, min: -32768 },
            comfortTemperatureMin: #{ id: 0x0004, type: "int16", write: true, min: -32768 },
            comfortHumidityMin: #{ id: 0x0005, type: "uint16", write: true, max: 65535 },
            comfortHumidityMax: #{ id: 0x0006, type: "uint16", write: true, max: 65535 },
            temperatureUnits: #{ id: 0x0007, type: "uint16", write: true, max: 65535 },
            temperatureCalibration: #{ id: 0x2003, type: "int16", write: true, min: -32768 },
            humidityCalibration: #{ id: 0x2004, type: "int16", write: true, min: -32768 },
        }),
        battery(),
        temperature(),
        humidity(),
        bind_cluster("genPollCtrl"),
        comfort("comfort_temperature_min", "comfortTemperatureMin", "Minimum temperature that is considered comfortable. The device will display ❄️ when the temperature is lower than this value. Note: wake up the device by pressing the button on the back before changing this value.", -10, 60, "°C"),
        comfort("comfort_temperature_max", "comfortTemperatureMax", "Maximum temperature that is considered comfortable. The device will display 🔥 when the temperature is higher than this value. Note: wake up the device by pressing the button on the back before changing this value.", -10, 60, "°C"),
        comfort("comfort_humidity_min", "comfortHumidityMin", "Minimum relative humidity that is considered comfortable. The device will display ☀️ when the humidity is lower than this value. Note: wake up the device by pressing the button on the back before changing this value.", 5, 95, "%"),
        comfort("comfort_humidity_max", "comfortHumidityMax", "Maximum relative humidity that is considered comfortable. The device will display 💧 when the humidity is higher than this value. Note: wake up the device by pressing the button on the back before changing this value.", 5, 95, "%"),
        enum_lookup(#{
            name: "temperature_units",
            lookup: [["celsius", 0], ["fahrenheit", 1]],
            cluster: "customSonoffSnzb02d",
            attribute: "temperatureUnits",
            entity_category: "config",
            description: "The unit of the temperature displayed on the device screen. Note: wake up the device by pressing the button on the back before changing this value.",
        }),
        numeric(#{
            name: "temperature_calibration",
            cluster: "customSonoffSnzb02d",
            attribute: "temperatureCalibration",
            entity_category: "config",
            description: "Offset to add/subtract to the reported temperature",
            value_min: -50,
            value_max: 50,
            scale: 100,
            value_step: 0.1,
            unit: "°C",
        }),
        numeric(#{
            name: "humidity_calibration",
            cluster: "customSonoffSnzb02d",
            attribute: "humidityCalibration",
            entity_category: "config",
            description: "Offset to add/subtract to the reported relative humidity",
            value_min: -50,
            value_max: 50,
            scale: 100,
            value_step: 0.1,
            unit: "%",
        }),
    ],
});
