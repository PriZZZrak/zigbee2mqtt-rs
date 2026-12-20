'use strict';
// The definitions zigbee2mqtt doesn't have: `origin` in docs/verified.yaml says where each comes
// from. Checked against herdsman-converters, so that none is unmarked or marked in error.
const fs = require('node:fs');

/** The models of a verified.yaml text with an `origin`. Each entry is one line; any other throws. */
function originModels(text) {
  const models = new Set();
  for (const line of text.split('\n')) {
    const entry = /^("(?:[^"\\]|\\.)*"): \{(.*)\}\s*(?:#.*)?$/.exec(line);
    if (!entry) {
      if (!line.trim() || line.startsWith('#')) continue;
      throw new Error(`verified.yaml: not a one-line entry: ${line}`);
    }
    // outside the quoted values, which may hold any text
    const keys = entry[2].replace(/"(?:[^"\\]|\\.)*"/g, '""');
    if (/(?:^|,)\s*origin:\s*\S/.test(keys)) {
      models.add(JSON.parse(entry[1]));
    }
  }
  return models;
}

const strings = (list) => [...list.matchAll(/"([^"]+)"/g)].map((m) => m[1]);

/**
 * What a script matches: its zigbee models (lower case, as herdsman matches them) and its
 * `manufacturer/modelID` fingerprints.
 */
function matchesOf(script) {
  const zigbeeModels = [
    ...script.matchAll(/^ {4}zigbee_model:\s*\[([^\]]*)\]/gm),
  ].flatMap((m) => strings(m[1]).map((s) => s.toLowerCase()));
  const fingerprints = [...script.matchAll(/#\{([^{}]*)\}/g)].flatMap(
    ([, map]) => {
      const id = /\bmodel_id:\s*"([^"]+)"/.exec(map)?.[1];
      const manufacturer = /\bmanufacturer_name:\s*"([^"]+)"/.exec(map)?.[1];
      return id && manufacturer ? [`${manufacturer}/${id}`] : [];
    },
  );
  return { zigbeeModels, fingerprints };
}

/** What herdsman's definitions match: zigbee model / fingerprint → the definition's model. */
function herdsmanMatches(definitions) {
  const zigbeeModels = new Map();
  const fingerprints = new Map();
  for (const d of definitions) {
    for (const z of d.zigbeeModel ?? []) {
      zigbeeModels.set(z.toLowerCase(), d.model);
    }
    const all = [
      ...(d.fingerprint ?? []),
      ...(d.whiteLabel ?? []).flatMap((w) => w.fingerprint ?? []),
    ];
    for (const f of all) {
      if (!f.manufacturerName) continue;
      // a white label's fingerprint may leave out the modelID
      for (const id of f.modelID ? [f.modelID] : (d.zigbeeModel ?? [])) {
        fingerprints.set(`${f.manufacturerName}/${id}`, d.model);
      }
    }
  }
  return { zigbeeModels, fingerprints };
}

/**
 * The problems, one line each: a script of a model herdsman-converters doesn't have without an
 * `origin`, and an `origin` whose model or device it has (by now, under another model maybe).
 * `scripts` maps our models to their files, `herdsmanModels` are its models and white labels.
 */
function checkOrigins({ scripts, verified, herdsmanModels, definitions }) {
  const origins = originModels(fs.readFileSync(verified, 'utf8'));
  const theirs = herdsmanMatches(definitions);
  const problems = [];
  for (const [model, script] of scripts) {
    if (!origins.has(model)) {
      if (!herdsmanModels.has(model)) {
        problems.push(
          `${model}: not in zigbee-herdsman-converters, add its origin to docs/verified.yaml (${script})`,
        );
      }
      continue;
    }
    const ours = matchesOf(fs.readFileSync(script, 'utf8'));
    const same =
      (herdsmanModels.has(model) ? model : undefined) ??
      ours.zigbeeModels.map((z) => theirs.zigbeeModels.get(z)).find((m) => m) ??
      ours.fingerprints.map((f) => theirs.fingerprints.get(f)).find((m) => m);
    if (same) {
      problems.push(
        `${model}: has an origin, but zigbee-herdsman-converters has the device as ${same}: compare them (${script})`,
      );
    }
  }
  return problems;
}

module.exports = { checkOrigins, herdsmanMatches, matchesOf, originModels };
