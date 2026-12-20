// A zigbee2mqtt external converter as a CommonJS module with several definitions.
const fz = require('zigbee-herdsman-converters/converters/fromZigbee');
const exposes = require('zigbee-herdsman-converters/lib/exposes');

console.log('loaded');

const base = {
  vendor: 'Acme',
  description: 'Door sensor',
  fromZigbee: [fz.ias_contact_alarm_1],
  toZigbee: [],
  exposes: [exposes.presets.contact()],
};

module.exports = [
  { ...base, zigbeeModel: ['ACME-1'], model: 'ACME-1' },
  { ...base, zigbeeModel: ['ACME-2'], model: 'ACME-2' },
];
