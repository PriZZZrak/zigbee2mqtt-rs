// easyiot ZB-MPL01 — Smart plug with Metering
// Port of the zigbee-herdsman-converters definition (src/devices/easyiot.ts, "ZB-MPL01").

device(#{
    fingerprint: [
        #{ model_id: "ZB-MPL01", manufacturer_name: "easyiot" },
    ],
    model: "ZB-MPL01",
    vendor: "easyiot",
    description: "Smart plug with Metering",
    ota: true,

    extend: [
        on_off(#{ power_on_behavior: true }),
        electricity_meter(),
        custom_cluster("genOnOff", 6, #{ "childLock": #{ id: 32784, type: 16, write: true } }),
        binary(#{ name: "child_safety_lock", cluster: "genOnOff", attribute: "childLock", value_on: ["ON", true], value_off: ["OFF", false], description: "Enables/disables physical input on the device", entity_category: "config", reporting: false }),
    ],
});
