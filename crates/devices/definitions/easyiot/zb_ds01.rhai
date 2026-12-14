// easyiot ZB-DS01 — Contact sensor
// Port of the zigbee-herdsman-converters definition (src/devices/easyiot.ts, "ZB-DS01").

device(#{
    fingerprint: [
        #{ type: "EndDevice", model_id: "DS01", manufacturer_name: "easyiot" },
        #{ type: "EndDevice", model_id: "ZB-DS01", manufacturer_name: "easyiot" },
    ],
    model: "ZB-DS01",
    vendor: "easyiot",
    description: "Contact sensor",

    extend: [
        battery(),
        ias_zone_alarm(#{ zone_type: "generic", zone_attributes: ["alarm_1", "battery_low"] }),
    ],
});
