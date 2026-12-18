// AsteroID Sensor Unit T1 Z — Temperature sensor
// Port of the zigbee-herdsman-converters definition (src/devices/asteroid.ts, "Sensor Unit T1 Z").

import "local";

device(#{
    zigbee_model: ["Sensor Unit T1 Z"],
    model: "Sensor Unit T1 Z",
    vendor: "AsteroID",
    description: "Temperature sensor",

    // the DS18B20 probe's status gets its name; the temperature is unavailable while the probe
    // reports an error
    override_ha_discovery_payload: |payload, options| {
        let payload = local::probe_name(payload, "DS18B20");
        local::probe_availability(payload, ["temperature"])
    },

    extend: [
        temperature(),
        binary(#{ name: "sensor_status", cluster: "genBinaryInput", attribute: "presentValue", value_on: ["OK", 1], value_off: ["ERROR", 0], description: "DS18B20 connection status", access: "STATE_GET", reporting: #{ min: 1, max: 60, change: 1 }, entity_category: "diagnostic" }),
        numeric(#{ name: "temperature_offset", cluster: "genAnalogOutput", attribute: "presentValue", description: "Temperature offset", unit: "°C", value_min: -10, value_max: 10, value_step: 0.1, precision: 1, entity_category: "config" }),
        enum_lookup(#{ name: "reset_pairing", cluster: "genBinaryOutput", attribute: "presentValue", lookup: [["RESET", 1]], description: "Reset Zigbee pairing (device leaves the network)", access: "SET", entity_category: "config" }),
    ],
});
