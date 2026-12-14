#!/usr/bin/env node
'use strict';
// Regenerates crates/api/src/homeassistant/discovery/lookup.json: zigbee2mqtt's
// `*_DISCOVERY_LOOKUP` tables (the entity category, device class, icon, ... of an expose by
// name). They are module constants of `dist/extension/homeassistant.js`, not exported, so each
// object literal is cut out of the file and evaluated; key order is kept.
//
//   HA_JS="$(.claude/skills/ha-discovery/scripts/z2m-setup.sh)"
//   node .claude/skills/ha-discovery/scripts/lookup.js "$HA_JS" crates/api/src/homeassistant/discovery/lookup.json
const fs = require('node:fs');
const vm = require('node:vm');

const [haJs, out] = process.argv.slice(2);
if (!haJs || !out) {
  console.error('usage: lookup.js <dist/extension/homeassistant.js> <lookup.json>');
  process.exit(2);
}
const source = fs.readFileSync(haJs, 'utf8');

/** The object literal assigned to `const <name> = {...};`, evaluated. */
function table(name) {
  const start = source.indexOf(`const ${name} = {`);
  if (start < 0) throw new Error(`${name} not found in ${haJs}`);
  const open = source.indexOf('{', start);
  let depth = 0;
  for (let i = open; i < source.length; i++) {
    if (source[i] === '{') depth++;
    else if (source[i] === '}' && --depth === 0) {
      return vm.runInNewContext(`(${source.slice(open, i + 1)})`);
    }
  }
  throw new Error(`${name} is not closed`);
}

const lookup = {
  config_switch: table('CONFIG_SWITCH_DISCOVERY_LOOKUP'),
  binary: table('BINARY_DISCOVERY_LOOKUP'),
  numeric: table('NUMERIC_DISCOVERY_LOOKUP'),
  enum: table('ENUM_DISCOVERY_LOOKUP'),
  list: table('LIST_DISCOVERY_LOOKUP'),
};
fs.writeFileSync(out, JSON.stringify(lookup));
console.error(`${out}: ${Object.entries(lookup).map(([k, v]) => `${k} ${Object.keys(v).length}`).join(', ')}`);
