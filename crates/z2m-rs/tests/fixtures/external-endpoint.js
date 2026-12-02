"use strict";
// Synthetic external converter with a device-dependent endpoint function.
// The Lytko converter is intentionally local-only, so this fixture keeps the
// `endpoint: () => ({l1: 1, l2: 2})` regression in the public test suite.
const definition = {
    zigbeeModel: ["EP-TEST"],
    model: "EP-TEST",
    vendor: "Test",
    description: "Endpoint function test",
    fromZigbee: [],
    toZigbee: [],
    exposes: [
        {
            type: "climate",
            name: "climate",
            endpoint: "l1",
            features: [
                {type: "numeric", name: "local_temperature", property: "local_temperature_l1", access: 1},
                {type: "numeric", name: "occupied_heating_setpoint", property: "occupied_heating_setpoint_l1", access: 7},
            ],
        },
        {
            type: "climate",
            name: "climate",
            endpoint: "l2",
            features: [
                {type: "numeric", name: "local_temperature", property: "local_temperature_l2", access: 1},
                {type: "numeric", name: "occupied_heating_setpoint", property: "occupied_heating_setpoint_l2", access: 7},
            ],
        },
    ],
    endpoint: () => ({l1: 1, l2: 2}),
};

module.exports = {definitions: [definition]};
