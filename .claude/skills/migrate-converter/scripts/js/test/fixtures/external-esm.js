// A zigbee2mqtt external converter as an ES module with one definition.
import * as m from 'zigbee-herdsman-converters/lib/modernExtend';

export default {
  zigbeeModel: ['ACME-3'],
  model: 'ACME-3',
  vendor: 'Acme',
  description: 'Plug',
  extend: [m.onOff({ powerOnBehavior: false })],
};
