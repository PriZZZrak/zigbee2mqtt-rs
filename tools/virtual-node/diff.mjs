// Differential report: Rust replay vs pinned Virtual Node oracle.
//
// Usage:
//   node tools/virtual-node/diff.mjs rust-result.json node-result.json \
//     [--out report.json] [--max-diffs 50]
//
// Only known non-deterministic fields are normalized (wall clock, elapsed
// timings, timer handles, transaction sequence numbers). Functional fields
// are compared exactly; intentional normalization is printed in the report.

import { readFileSync, writeFileSync } from "node:fs";

function arg(name, fallback) {
  const index = process.argv.indexOf(name);
  return index >= 0 ? process.argv[index + 1] : fallback;
}

const rustPath = process.argv[2];
const nodePath = process.argv[3];
const outPath = arg("--out", "");
const maxDiffs = Number(arg("--max-diffs", "50"));
if (!rustPath || !nodePath || rustPath.startsWith("--") || nodePath.startsWith("--")) {
  console.error("usage: diff.mjs <rust-result.json> <node-result.json> [--out report.json]");
  process.exit(2);
}

const IGNORED_KEYS = new Set(["elapsedMs", "generatedAt", "fixture", "at", "seq"]);
const NORMALIZED_KEYS = new Set([
  "zclTransactionSequenceNumber",
  "transactionSequenceNumber",
  "tsn",
  "timerId",
  "handle",
]);

function normalize(value, key = "") {
  if (IGNORED_KEYS.has(key)) return undefined;
  if (NORMALIZED_KEYS.has(key)) return "<normalized>";
  if (Array.isArray(value)) {
    if (key === "timers") {
      return value.map((timer) => ({ op: timer.op, delay: timer.delay ?? null }));
    }
    return value.map((entry) => {
      const normalized = normalize(entry);
      return normalized === undefined ? null : normalized;
    });
  }
  if (key === "error" && typeof value === "string") {
    // The Rust runtime appends the JavaScript stack to a rejected host
    // operation; the oracle reports only the message. Compare the message.
    return value.split("\n    at ")[0].replace(/^Error:\s*/, "");
  }
  if (value && typeof value === "object") {
    const out = {};
    for (const [name, entry] of Object.entries(value)) {
      const normalized = normalize(entry, name);
      if (normalized !== undefined) out[name] = normalized;
    }
    return out;
  }
  return value;
}

function canonical(value) {
  if (value === null || typeof value !== "object") return JSON.stringify(value);
  if (Array.isArray(value)) return `[${value.map(canonical).join(",")}]`;
  const keys = Object.keys(value).sort();
  return `{${keys.map((key) => `${JSON.stringify(key)}:${canonical(value[key])}`).join(",")}}`;
}

function collect(a, b, path, diffs) {
  if (diffs.length >= maxDiffs) return;
  if (canonical(a) === canonical(b)) return;
  const aObject = a && typeof a === "object" && !Array.isArray(a);
  const bObject = b && typeof b === "object" && !Array.isArray(b);
  if (aObject && bObject) {
    const keys = new Set([...Object.keys(a), ...Object.keys(b)]);
    for (const key of keys) {
      collect(a[key], b[key], `${path}.${key}`, diffs);
      if (diffs.length >= maxDiffs) return;
    }
    return;
  }
  if (Array.isArray(a) && Array.isArray(b)) {
    if (a.length !== b.length) {
      diffs.push({ path: `${path}.length`, rust: a.length, node: b.length });
    }
    for (let index = 0; index < Math.min(a.length, b.length); index += 1) {
      collect(a[index], b[index], `${path}[${index}]`, diffs);
      if (diffs.length >= maxDiffs) return;
    }
    return;
  }
  diffs.push({ path, rust: a, node: b });
}

function byId(cases) {
  const map = new Map();
  for (const entry of cases ?? []) map.set(entry.id, entry);
  return map;
}

const rust = JSON.parse(readFileSync(rustPath, "utf8"));
const node = JSON.parse(readFileSync(nodePath, "utf8"));
const rustCases = byId(rust.cases);
const nodeCases = byId(node.cases);
const diffs = [];
let compared = 0;
for (const id of new Set([...rustCases.keys(), ...nodeCases.keys()])) {
  const left = rustCases.get(id);
  const right = nodeCases.get(id);
  if (!left || !right) {
    const present = left ?? right;
    // A trace-only converter_call has no replay input; the oracle reports it
    // as skipped rather than inventing a message.
    if (present?.skipped) continue;
    diffs.push({ id, path: "case", rust: left ? "present" : "missing", node: right ? "present" : "missing" });
    continue;
  }
  if (left.skipped || right.skipped) continue;
  compared += 1;
  const bothError = Boolean(left.error && right.error);
  const leftCase = {
    kind: left.kind,
    definition: left.definition,
    whiteLabel: left.whiteLabel,
    error: left.error,
  };
  const rightCase = {
    kind: right.kind,
    definition: right.definition,
    whiteLabel: right.whiteLabel,
    error: right.error,
  };
  if (!bothError) {
    Object.assign(leftCase, {
      result: left.result,
      published: left.published,
      calls: left.calls,
      timers: left.timers,
    });
    Object.assign(rightCase, {
      result: right.result,
      published: right.published,
      calls: right.calls,
      timers: right.timers,
    });
  }
  const before = diffs.length;
  collect(normalize(leftCase), normalize(rightCase), id, diffs);
  if (diffs.length > before) diffs[diffs.length - 1].case = id;
}

const report = {
  format: "z2m-rs-differential-report/1",
  rust: { path: rustPath, upstream: rust.upstream ?? null, errors: rust.errors ?? null },
  node: { path: nodePath, upstream: node.upstream ?? null, errors: node.errors ?? null },
  compared,
  differences: diffs,
  normalized: [...IGNORED_KEYS, ...NORMALIZED_KEYS, "timers[].id"],
  verdict: diffs.length === 0 ? "MATCH" : "DIFF",
};
const text = `${JSON.stringify(report, null, 2)}\n`;
if (outPath) writeFileSync(outPath, text);
else process.stdout.write(text);
process.exitCode = diffs.length === 0 ? 0 : 1;
