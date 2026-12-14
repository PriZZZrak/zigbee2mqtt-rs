// easyiot ZB-MS01 — Motion sensor
// Port of the zigbee-herdsman-converters definition (src/devices/easyiot.ts, "ZB-MS01").

device(#{
    fingerprint: [
        #{ type: "EndDevice", model_id: "MS01", manufacturer_name: "easyiot" },
        #{ type: "EndDevice", model_id: "ZB-MS01", manufacturer_name: "easyiot" },
    ],
    model: "ZB-MS01",
    vendor: "easyiot",
    description: "Motion sensor",

    extend: [
        battery(),
        ias_zone_alarm(#{ zone_type: "generic", zone_attributes: ["alarm_1", "battery_low"] }),
    ],
});
