'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { test } = require('node:test');
const { checkOrigins, originModels } = require('../lib/origins');

test('originModels reads the entries with an origin', () => {
  const models = originModels(
    [
      '# a comment',
      '"A": {date: 2026-12-20}',
      '"B \\"x\\"": {date: 2026-12-20, origin: "a file, b.js"}',
      '"C": {date: 2026-12-20, verified: "paired, origin: unknown"}',
      '',
    ].join('\n'),
  );
  assert.deepEqual([...models], ['B "x"']);
  assert.throws(() => originModels('"A":\n  origin: "x"\n'), /one-line/);
});

/** The problems of one script of model `OURS`, against a herdsman with one definition. */
function problems({ script, origin, theirs }) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'origins-'));
  try {
    const file = path.join(dir, 'ours.rhai');
    const verified = path.join(dir, 'verified.yaml');
    fs.writeFileSync(file, script);
    fs.writeFileSync(
      verified,
      `"OURS": {date: 2026-12-20${origin ? ', origin: "x"' : ''}}\n`,
    );
    return checkOrigins({
      scripts: new Map([['OURS', file]]),
      verified,
      herdsmanModels: new Set([theirs.model]),
      definitions: [theirs],
    });
  } finally {
    fs.rmSync(dir, { recursive: true });
  }
}

const SCRIPT =
  'device(#{\n    zigbee_model: ["Acme.1"],\n' +
  '    fingerprint: [#{ model_id: "TS0601", manufacturer_name: "_TZE200_a" }],\n});\n';

test('a definition herdsman lacks needs an origin', () => {
  const theirs = { model: 'OTHER', zigbeeModel: ['other'] };
  assert.match(
    problems({ script: SCRIPT, origin: false, theirs })[0],
    /^OURS: not in zigbee-herdsman-converters/,
  );
  assert.deepEqual(problems({ script: SCRIPT, origin: true, theirs }), []);
});

test('an origin is refused once herdsman has the model or the device', () => {
  const has = [
    { model: 'OURS' },
    { model: 'NEW', zigbeeModel: ['ACME.1'] },
    {
      model: 'NEW',
      fingerprint: [{ modelID: 'TS0601', manufacturerName: '_TZE200_a' }],
    },
    {
      model: 'NEW',
      zigbeeModel: ['TS0601'],
      whiteLabel: [
        { model: 'W', fingerprint: [{ manufacturerName: '_TZE200_a' }] },
      ],
    },
  ];
  for (const theirs of has) {
    assert.match(
      problems({ script: SCRIPT, origin: true, theirs })[0],
      new RegExp(`has the device as ${theirs.model}:`),
    );
  }
  assert.deepEqual(
    problems({ script: SCRIPT, origin: false, theirs: { model: 'OURS' } }),
    [],
  );
});
