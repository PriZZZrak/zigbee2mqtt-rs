'use strict';
// --external: definitions of a zigbee2mqtt external converter. Each run is a process of its own,
// as the converter in use is global.
const assert = require('node:assert/strict');
const { spawnSync } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { test } = require('node:test');

const js = path.join(__dirname, '..');
const fixture = (name) => path.join(__dirname, 'fixtures', name);
const run = (script, args, input) =>
  spawnSync(process.execPath, [path.join(js, script), ...args], {
    encoding: 'utf8',
    input,
  });

const names = (definition) => definition.exposes.map((e) => e.name ?? e.type);

test('a CommonJS converter: the definition asked for, its output kept out of the JSON', () => {
  const file = fixture('external-cjs.js');
  const r = run('hc-definition.js', ['ACME-2', '--external', file]);
  assert.equal(r.status, 0, r.stderr);
  const d = JSON.parse(r.stdout);
  assert.equal(d.model, 'ACME-2');
  assert.equal(d.source_file, file);
  assert.equal(d.source_url, undefined);
  assert.ok(names(d).includes('contact'));
  assert.match(r.stderr, /loaded/);
});

test('an ES module, in a batch', () => {
  const r = run(
    'hc-definition.js',
    ['--batch', '--external', fixture('external-esm.js')],
    '["ACME-3"]\n["SNZB-02LD"]\n',
  );
  assert.equal(r.status, 0, r.stderr);
  const [own, other] = r.stdout.trim().split('\n').map(JSON.parse);
  assert.equal(own.model, 'ACME-3');
  assert.ok(names(own).includes('switch'));
  // herdsman's own definitions aren't searched
  assert.match(other.error, /'SNZB-02LD' not found in .*external-esm\.js/);
});

test('a file without a definition is refused', () => {
  const r = run('hc-definition.js', [
    'X',
    '--external',
    fixture('args-cli.js'),
  ]);
  assert.notEqual(r.status, 0);
  assert.equal(r.stdout, '');
});

test('converter-fixture records an external converter', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'external-'));
  try {
    const spec = path.join(dir, 'spec.json');
    const message = {
      cluster: 'ssIasZone',
      type: 'commandStatusChangeNotification',
      data: { zonestatus: 1 },
    };
    const device = { model: 'ACME-1', messages: [message], sets: [] };
    fs.writeFileSync(spec, JSON.stringify([device]));
    const r = run('converter-fixture.js', [
      spec,
      '--external',
      fixture('external-cjs.js'),
    ]);
    assert.equal(r.status, 0, r.stderr);
    assert.match(r.stdout, /"contact":\s*false/);
  } finally {
    fs.rmSync(dir, { recursive: true });
  }
});
