'use strict';
// node --test test/  (needs NODE_PATH from hc-setup.sh)
const assert = require('node:assert/strict');
const { test } = require('node:test');
const {
  extendElementPositions,
  loadRecorded,
  topLevelNames,
} = require('../lib/dump/local');
const { recordArray } = require('../lib/dump/record');

test("a device file's top-level functions and constants, not its imports", () => {
  const src = [
    'const m = __importStar(require("../lib/modernExtend"));',
    'const utils_1 = require("../lib/utils");',
    'const sr260Keys = [1, 2];',
    'const sr260 = () => {',
    '    const inner = 1;',
    '};',
    'function heiwaThermostat() {}',
    'exports.definitions = [];',
  ].join('\n');
  assert.deepEqual(topLevelNames(src), [
    'sr260Keys',
    'sr260',
    'heiwaThermostat',
  ]);
});

test('only the elements of an `extend` list are at its top level', () => {
  const src = 'extend: [a(), m.b({ c: d() }), ...e("]")], f()';
  const top = extendElementPositions(src);
  const at = (s) => top.has(src.indexOf(s));
  assert.ok(at('a()'));
  assert.ok(at('m.b('));
  assert.ok(at('e('));
  assert.ok(!at('d()'), 'inside an argument');
  assert.ok(!at('f()'), 'after the list');
});

test('the extends of an array are named with their index, a named one kept', () => {
  const named = { exposes: [] };
  Object.defineProperty(named, '__call', { value: { name: 'm.onOff' } });
  const arr = [
    named,
    { fromZigbee: [] },
    { model: 'a definition', exposes: [] },
  ];
  recordArray(arr, 'nodon.nodonPilotWire', [true]);
  assert.equal(arr[0].__call.name, 'm.onOff');
  assert.equal(arr[1].__call.name, 'nodon.nodonPilotWire');
  assert.equal(arr[1].__call.part, 1);
  assert.equal(arr[2].__call, undefined, 'a definition is no extend');
});

test('a local function in `extend` is named, with its source', () => {
  const sr260 = loadRecorded('control4.js').find((d) => d.model === 'C4-SR260');
  const call = sr260.extend[0].__call;
  assert.equal(call.name, 'control4.sr260');
  assert.match(call.source, /c4\.zr\.mot/);
});

test('the sources of converters stay as herdsman wrote them', () => {
  const amina = loadRecorded('amina.js').find((d) => d.model === 'amina S');
  const src = amina.fromZigbee.map((c) => String(c.convert ?? '')).join('\n');
  assert.ok(!src.includes('__dump'), src);
});
