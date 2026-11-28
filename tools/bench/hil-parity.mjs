// Offline Node oracle for the saved HIL profile (2026-11-27/28).
//
// Produces a deterministic JSON description of the pinned converter behavior
// for the three paired devices: exact definition identity, supported toZigbee
// keys, exposes, fromZigbee results for recorded/reconstructed messages and
// the host calls made by configure/set/get. The Rust side consumes the same
// fixture in crates/z2m-rs/tests/hil_parity.rs.
//
// This script does not touch hardware, MQTT or the network.

import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { invokeConverter, makeEndpoint } from "./call.mjs";
import { MockHost } from "./mocks.mjs";
import { createUpstream } from "./upstream.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "..", "..");

function arg(name, fallback) {
  const index = process.argv.indexOf(name);
  return index >= 0 ? process.argv[index + 1] : fallback;
}

const packageRoot = resolve(
  arg("--package", join(root, ".upstream/zigbee2mqtt/node_modules/zigbee-herdsman-converters")),
);
const externalPath = resolve(
  arg("--external", join(root, "tools/bench/fixtures/external/L101Ze_z2m.js")),
);
const outPath = resolve(arg("--out", join(root, "crates/z2m-rs/tests/fixtures/hil-profile/node-expectations.json")));

if (!existsSync(packageRoot)) throw new Error(`converter package not found: ${packageRoot}`);
if (!existsSync(externalPath)) throw new Error(`external converter not found: ${externalPath}`);

const upstream = createUpstream({ packageRoot, externalPath });

const profiles = [
  {
    ieee: "0xa4c13887bf43cc0f",
    model: "TS0601",
    spec: { source: "package", file: "nous.js", index: 3, model: "TS0601" },
    device: {
      ieeeAddr: "0xa4c13887bf43cc0f",
      networkAddress: 16674,
      modelID: "TS0601",
      manufacturerName: "_TZE200_locansqn",
      manufacturerID: 4417,
      type: "EndDevice",
      powerSource: "Battery",
      endpoints: [{ id: 1, inputClusters: ["manuSpecificTuya", "genBasic"], outputClusters: [] }],
    },
  },
  {
    ieee: "0x404ccafffe5c4ce0",
    model: "L101Ze.v2",
    spec: { source: "external", model: "L101Ze.v2" },
    device: {
      ieeeAddr: "0x404ccafffe5c4ce0",
      networkAddress: 18008,
      modelID: "L101Ze.v2",
      manufacturerName: "LYTKO",
      manufacturerID: 30583,
      type: "Router",
      powerSource: "Mains (single phase)",
      endpoints: [
        { id: 1, inputClusters: ["hvacThermostat", "seMetering", "haElectricalMeasurement"], outputClusters: [] },
        { id: 3, inputClusters: ["genBinaryInput"], outputClusters: [] },
      ],
    },
  },
  {
    ieee: "0x1020bafffef50ee8",
    model: "L101Ze.v2-TT",
    spec: { source: "external", model: "L101Ze.v2-TT" },
    device: {
      ieeeAddr: "0x1020bafffef50ee8",
      networkAddress: 41997,
      modelID: "L101Ze.v2-TT",
      manufacturerName: "LYTKO",
      manufacturerID: 30583,
      type: "Router",
      powerSource: "Mains (single phase)",
      endpoints: [
        { id: 1, inputClusters: ["hvacThermostat", "seMetering", "haElectricalMeasurement"], outputClusters: [] },
        { id: 2, inputClusters: ["hvacThermostat", "seMetering", "haElectricalMeasurement"], outputClusters: [] },
      ],
    },
  },
];

function exposesOf(definition) {
  const list = typeof definition.exposes === "function" ? definition.exposes() : definition.exposes;
  return (list ?? []).map((expose) => ({
    name: expose.name ?? null,
    type: expose.type,
    access: typeof expose.access === "number" ? expose.access : null,
  }));
}

function keysOf(definition) {
  const set = new Set();
  const get = new Set();
  for (const converter of definition.toZigbee ?? []) {
    const keys = Array.isArray(converter.key) ? converter.key : [converter.key];
    for (const key of keys) {
      if (!key) continue;
      if (converter.convertSet) set.add(key);
      if (converter.convertGet) get.add(key);
    }
  }
  return { keys: [...new Set([...set, ...get])].sort(), set: [...set].sort(), get: [...get].sort() };
}

async function runCase(prepared, scenario, host) {
  const { device, endpoint } = makeEndpoint(scenario, host, upstream.zcl());
  const result = await invokeConverter({
    upstream,
    scenario,
    prepared,
    host,
    device,
    endpoint,
    iteration: 0,
  });
  return {
    result: result.result,
    calls: result.calls,
  };
}

const output = { profile: "hil-2026-11-27", devices: {}, fromZigbee: [], commands: [], configure: [] };

for (const entry of profiles) {
  const prepared = upstream.prepare(entry.spec);
  output.devices[entry.ieee] = {
    model: prepared.definition.model,
    vendor: prepared.definition.vendor,
    description: prepared.definition.description,
    source: prepared.source,
    file: prepared.source === "external" ? null : prepared.file,
    index: prepared.index ?? null,
    exposes: exposesOf(prepared.definition),
    toZigbee: keysOf(prepared.definition),
    hasConfigure: Boolean(prepared.definition.configure),
    hasOnEvent: Boolean(prepared.definition.onEvent),
  };

  if (entry.ieee === "0xa4c13887bf43cc0f") {
    output.fromZigbee.push({
      ieee: entry.ieee,
      cluster: "manuSpecificTuya",
      type: "commandDataReport",
      data: {
        dpValues: [
          { dp: 1, datatype: 2, data: [0, 0, 0, 254] },
          { dp: 2, datatype: 2, data: [0, 0, 0, 33] },
          { dp: 4, datatype: 2, data: [0, 0, 0, 35] },
        ],
      },
      expected: await runCase(
        prepared,
        {
          kind: "fromZigbee",
          device: entry.device,
          endpointId: 1,
          msg: {
            type: "commandDataReport",
            cluster: "manuSpecificTuya",
            data: {
              dpValues: [
                { dp: 1, datatype: 2, data: [0, 0, 0, 254] },
                { dp: 2, datatype: 2, data: [0, 0, 0, 33] },
                { dp: 4, datatype: 2, data: [0, 0, 0, 35] },
              ],
            },
          },
        },
        new MockHost({ zcl: upstream.zcl() }),
      ),
    });
    output.commands.push({
      ieee: entry.ieee,
      key: "temperature_report_interval",
      kind: "set",
      value: 30,
      expected: await runCase(
        prepared,
        { kind: "set", device: entry.device, endpointId: 1, key: "temperature_report_interval", value: 30 },
        new MockHost({ zcl: upstream.zcl() }),
      ),
    });
    output.configure.push({
      ieee: entry.ieee,
      expected: await runCase(
        prepared,
        { kind: "configure", device: entry.device, endpointId: 1 },
        new MockHost({ zcl: upstream.zcl() }),
      ),
    });
  }

  if (entry.ieee === "0x404ccafffe5c4ce0") {
    output.fromZigbee.push({
      ieee: entry.ieee,
      cluster: "hvacThermostat",
      type: "attributeReport",
      data: { localTemp: 2887, occupiedHeatingSetpoint: 2800, systemMode: 0, runningState: 0 },
      expected: await runCase(
        prepared,
        {
          kind: "fromZigbee",
          device: entry.device,
          endpointId: 1,
          msg: {
            type: "attributeReport",
            cluster: "hvacThermostat",
            data: { localTemp: 2887, occupiedHeatingSetpoint: 2800, systemMode: 0, runningState: 0 },
          },
        },
        new MockHost({ zcl: upstream.zcl() }),
      ),
    });
    output.commands.push({
      ieee: entry.ieee,
      key: "occupied_heating_setpoint",
      kind: "set",
      value: 28.5,
      expected: await runCase(
        prepared,
        { kind: "set", device: entry.device, endpointId: 1, key: "occupied_heating_setpoint", value: 28.5 },
        new MockHost({ zcl: upstream.zcl() }),
      ),
    });
    output.commands.push({
      ieee: entry.ieee,
      key: "local_temperature",
      kind: "get",
      expected: await runCase(
        prepared,
        { kind: "get", device: entry.device, endpointId: 1, key: "local_temperature" },
        new MockHost({ zcl: upstream.zcl() }),
      ),
    });
    output.configure.push({
      ieee: entry.ieee,
      expected: await runCase(
        prepared,
        { kind: "configure", device: entry.device, endpointId: 1 },
        new MockHost({ zcl: upstream.zcl() }),
      ),
    });
  }

  if (entry.ieee === "0x1020bafffef50ee8") {
    output.fromZigbee.push({
      ieee: entry.ieee,
      cluster: "hvacThermostat",
      type: "attributeReport",
      data: { localTemp: 2800, occupiedHeatingSetpoint: 2800, systemMode: 0, runningState: 0 },
      expected: await runCase(
        prepared,
        {
          kind: "fromZigbee",
          device: entry.device,
          endpointId: 2,
          msg: {
            type: "attributeReport",
            cluster: "hvacThermostat",
            data: { localTemp: 2800, occupiedHeatingSetpoint: 2800, systemMode: 0, runningState: 0 },
          },
        },
        new MockHost({ zcl: upstream.zcl() }),
      ),
    });
  }
}

writeFileSync(outPath, `${JSON.stringify(output, null, 2)}\n`);
console.log(`wrote ${outPath}`);
