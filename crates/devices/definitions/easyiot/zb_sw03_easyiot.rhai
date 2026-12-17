// easyiot ZB-SW03_easyiot — Zigbee 3-channel relay
// Port of the zigbee-herdsman-converters definition (src/devices/easyiot.ts, "ZB-SW03_easyiot").

device(#{
    fingerprint: [
        #{ model_id: "ZB-SW03", manufacturer_name: "easyiot" },
    ],
    model: "ZB-SW03_easyiot",
    vendor: "easyiot",
    description: "Zigbee 3-channel relay",
    ota: true,

    extend: [
        device_endpoints(#{ endpoints: [["l1", 1], ["l2", 2], ["l3", 3]] }),
        on_off(#{ endpoint_names: ["l1", "l2", "l3"], configure_reporting: false, power_on_behavior: true }),
        custom_cluster("genOnOff", 6, #{ "childLock": #{ id: 32784, type: 16, write: true } }),
        binary(#{ name: "child_safety_lock", cluster: "genOnOff", attribute: "childLock", value_on: ["ON", true], value_off: ["OFF", false], description: "Enables/disables physical input on the device", entity_category: "config", endpoint_name: ["l1", "l2", "l3"], reporting: false }),
        custom_cluster("genOnOff", 6, #{ "switchMode": #{ id: 32785, type: 16, write: true } }),
        binary(#{ name: "switch_mode", cluster: "genOnOff", attribute: "switchMode", value_on: ["ON", true], value_off: ["OFF", false], description: "When ON, the button is decoupled from the relay and can be used as a wireless switch to control other devices", entity_category: "config", endpoint_name: ["l1", "l2", "l3"], reporting: false }),
    ],
});
