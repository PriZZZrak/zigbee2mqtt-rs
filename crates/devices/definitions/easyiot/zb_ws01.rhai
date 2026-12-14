// easyiot ZB-WS01 — Water leak sensor
// Port of the zigbee-herdsman-converters definition (src/devices/easyiot.ts, "ZB-WS01").

device(#{
    fingerprint: [
        #{ type: "EndDevice", model_id: "WS01", manufacturer_name: "easyiot" },
        #{ type: "EndDevice", model_id: "ZB-WS01", manufacturer_name: "easyiot" },
    ],
    model: "ZB-WS01",
    vendor: "easyiot",
    description: "Water leak sensor",

    extend: [
        battery(),
        ias_zone_alarm(#{ zone_type: "generic", zone_attributes: ["alarm_1", "battery_low"] }),
    ],
});
