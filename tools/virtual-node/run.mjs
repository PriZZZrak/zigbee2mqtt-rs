// Virtual Node.js oracle for recorded zigbee2mqtt-rs traces.
//
// Runs the pinned upstream zigbee-herdsman-converters (and the configured
// external converter) against a fixture. It never opens a serial port, never
// contacts MQTT/Home Assistant and never sends a Zigbee command: the
// Device/Endpoint host boundary is the existing MockHost from tools/bench.
//
// Usage:
//   node tools/virtual-node/run.mjs --fixture trace.json --out node-result.json
//   node tools/virtual-node/run.mjs --fixture trace.json --package <dir> \
//     --external <L101Ze_z2m.js> --out - --strict

import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { invokeConverter, makeEndpoint } from "../bench/call.mjs";
import { installFixedClock } from "../bench/clock.mjs";
import { MockHost } from "../bench/mocks.mjs";
import { createUpstream } from "../bench/upstream.mjs";

installFixedClock();

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "..", "..");

function arg(name, fallback) {
  const index = process.argv.indexOf(name);
  return index >= 0 ? process.argv[index + 1] : fallback;
}

const fixturePath = resolve(arg("--fixture", ""));
const outPath = arg("--out", "-");
const packageRoot = resolve(
  arg("--package", join(root, ".upstream/zigbee2mqtt/node_modules/zigbee-herdsman-converters")),
);
const requestedExternal = arg("--external", undefined);
const localExternal = join(root, "tools/bench/fixtures/external/L101Ze_z2m.js");
const externalPath = requestedExternal === undefined
  ? (existsSync(localExternal) ? localExternal : null)
  : resolve(requestedExternal);
const strict = process.argv.includes("--strict");

if (!fixturePath || !existsSync(fixturePath)) {
  throw new Error(`fixture not found: ${fixturePath || "(missing --fixture)"}`);
}
if (!existsSync(packageRoot)) throw new Error(`converter package not found: ${packageRoot}`);
if (externalPath && !existsSync(externalPath)) {
  throw new Error(`external converter not found: ${externalPath}`);
}

const upstream = createUpstream({ packageRoot, externalPath });

function definitionSpec(identity) {
  if (!identity) throw new Error("event has no preceding definition_identity");
  const external = !identity.file;
  return {
    source: external ? "external" : "package",
    file: external ? undefined : identity.file,
    index: external ? undefined : identity.index,
    model: identity.fingerprint?.model ?? identity.model,
  };
}

function deviceFromFingerprint(identity) {
  const fingerprint = identity?.fingerprint ?? {};
  const endpoints = Array.isArray(fingerprint.endpoints)
    ? fingerprint.endpoints.map((endpoint) => ({
        id: endpoint.id ?? 1,
        profileID: endpoint.profileID ?? 0,
        deviceID: endpoint.deviceID ?? 0,
        inputClusters: endpoint.inputClusters ?? [],
        outputClusters: endpoint.outputClusters ?? [],
      }))
    : [{ id: 1, inputClusters: [], outputClusters: [] }];
  return {
    ieeeAddr: fingerprint.ieeeAddr ?? identity.ieee ?? "0x00124b0000000000",
    networkAddress: fingerprint.networkAddress ?? 0,
    modelID: fingerprint.model,
    manufacturerName: fingerprint.manufacturer,
    manufacturerID: fingerprint.manufacturerID ?? 0,
    type: fingerprint.type === "EndDevice" ? "EndDevice" : fingerprint.type === "Router" ? "Router" : "Unknown",
    powerSource: fingerprint.powerSource,
    applicationVersion: fingerprint.applicationVersion,
    stackVersion: fingerprint.stackVersion,
    hardwareVersion: fingerprint.hardwareVersion,
    zclVersion: fingerprint.zclVersion,
    dateCode: fingerprint.dateCode,
    softwareBuildID: fingerprint.softwareBuildID,
    endpoints,
  };
}

/** Turn exported telemetry events into deterministic converter cases. */
function casesFromEvents(events) {
  const identities = new Map();
  const cases = [];
  for (const event of events) {
    if (event.type === "definition_identity") {
      identities.set(String(event.ieee).toLowerCase(), event);
      continue;
    }
    if (event.type === "frame") {
      const identity = identities.get(String(event.ieee).toLowerCase());
      if (!identity) continue;
      if (!event.cluster || !event.data) continue;
      cases.push({
        id: `frame-${event.seq}`,
        kind: "fromZigbee",
        definition: definitionSpec(identity),
        device: deviceFromFingerprint(identity),
        endpointId: event.endpoint ?? 1,
        whiteLabel: Boolean(identity.whiteLabel),
        msg: {
          cluster: event.cluster,
          type: event.messageType ?? "attributeReport",
          data: event.data,
          linkquality: event.linkquality ?? 100,
          meta: {
            zclTransactionSequenceNumber: event.tsn ?? 1,
            manufacturerCode: event.manufacturerCode,
          },
        },
        state: {},
        options: {},
      });
      continue;
    }
    if (event.type === "converter_call" && event.kind && event.kind !== "fromZigbee") {
      // A converter call without its message payload cannot be replayed
      // faithfully. Keep it in the output as an explicit skip instead of
      // inventing input.
      cases.push({
        id: `call-${event.seq}`,
        kind: event.kind,
        skip: true,
        reason: "trace has no corresponding MQTT command/configure payload",
        ieee: event.ieee,
      });
    }
  }
  return cases;
}

function makeTimerRecorder() {
  const realSetTimeout = globalThis.setTimeout;
  const realClearTimeout = globalThis.clearTimeout;
  const realSetInterval = globalThis.setInterval;
  const realClearInterval = globalThis.clearInterval;
  const timers = [];
  const handles = new Set();
  const record = (op, id, delay) => timers.push({ op, id, delay });
  globalThis.setTimeout = (fn, delay, ...args) => {
    const handle = realSetTimeout(fn, delay, ...args);
    handles.add(handle);
    record("setTimeout", Number(handle) || handles.size, delay);
    return handle;
  };
  globalThis.clearTimeout = (handle) => {
    handles.delete(handle);
    record("clearTimeout", Number(handle) || 0, null);
    return realClearTimeout(handle);
  };
  globalThis.setInterval = (fn, delay, ...args) => {
    const handle = realSetInterval(fn, delay, ...args);
    handles.add(handle);
    record("setInterval", Number(handle) || handles.size, delay);
    return handle;
  };
  globalThis.clearInterval = (handle) => {
    handles.delete(handle);
    record("clearInterval", Number(handle) || 0, null);
    return realClearInterval(handle);
  };
  return {
    timers,
    dispose() {
      for (const handle of handles) {
        realClearTimeout(handle);
        realClearInterval(handle);
      }
      handles.clear();
      globalThis.setTimeout = realSetTimeout;
      globalThis.clearTimeout = realClearTimeout;
      globalThis.setInterval = realSetInterval;
      globalThis.clearInterval = realClearInterval;
    },
  };
}

const preparedCache = new Map();
function prepare(spec) {
  const key = JSON.stringify(spec);
  if (!preparedCache.has(key)) preparedCache.set(key, upstream.prepare(spec));
  return preparedCache.get(key);
}

async function runCase(scenario) {
  const started = Date.now();
  if (scenario.skip) {
    return {
      id: scenario.id,
      kind: scenario.kind,
      skipped: true,
      reason: scenario.reason,
      ieee: scenario.ieee,
    };
  }
  const recorder = makeTimerRecorder();
  try {
    const prepared = prepare(scenario.definition);
    const host = new MockHost({
      delayMs: scenario.hostDelayMs ?? 0,
      readValues: scenario.readValues ?? {},
      zcl: upstream.zcl(),
      hostErrors: scenario.hostErrors ?? {},
    });
    const { device, endpoint } = makeEndpoint(scenario, host, upstream.zcl());
    let result;
    if (scenario.kind === "configureThenFromZigbee") {
      await invokeConverter({
        upstream,
        scenario: { ...scenario, kind: "configure" },
        prepared,
        host,
        device,
        endpoint,
        iteration: 0,
      });
      result = await invokeConverter({
        upstream,
        scenario: { ...scenario, kind: "fromZigbee" },
        prepared,
        host,
        device,
        endpoint,
        iteration: 0,
      });
    } else {
      result = await invokeConverter({
        upstream,
        scenario,
        prepared,
        host,
        device,
        endpoint,
        iteration: 0,
      });
    }
    return {
      id: scenario.id,
      kind: scenario.kind,
      definition: {
        file: prepared.source === "external" ? null : (prepared.file ?? null),
        index: prepared.source === "external" ? null : (prepared.index ?? null),
        source: prepared.source,
        model: prepared.definition.model,
        vendor: prepared.definition.vendor,
        whiteLabel: Boolean(scenario.whiteLabel ?? false),
      },
      result: result.result,
      published: result.published,
      calls: result.calls,
      timers: recorder.timers,
      error: null,
      elapsedMs: Date.now() - started,
    };
  } catch (error) {
    return {
      id: scenario.id,
      kind: scenario.kind,
      result: null,
      published: [],
      calls: [],
      timers: recorder.timers,
      error: String(error?.message ?? error),
      elapsedMs: Date.now() - started,
    };
  } finally {
    recorder.dispose();
  }
}

const fixture = JSON.parse(readFileSync(fixturePath, "utf8"));
const cases = Array.isArray(fixture.cases) ? fixture.cases : casesFromEvents(fixture.events ?? []);
if (!Array.isArray(cases)) throw new Error("fixture has neither cases nor events");
const results = [];
for (const scenario of cases) results.push(await runCase(scenario));

const output = {
  format: "z2m-rs-differential-node/1",
  generatedAt: new Date().toISOString(),
  fixture: fixturePath,
  upstream: {
    zigbee2mqtt: "2.14.3",
    zigbee2mqttCommit: "3c841fdfd66c92239921ef84fde8f039c64e1662",
    zigbeeHerdsman: "11.2.0",
    converters: upstream.packageJson.version,
    external: externalPath,
  },
  cases: results,
  errors: results.filter((entry) => entry.error).length,
  skipped: results.filter((entry) => entry.skipped).length,
};

const text = `${JSON.stringify(output, null, 2)}\n`;
if (outPath === "-") process.stdout.write(text);
else writeFileSync(resolve(outPath), text);
if (strict && output.errors > 0) process.exitCode = 1;
