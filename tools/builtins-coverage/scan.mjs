#!/usr/bin/env node
// Import/module coverage for the QuickJS converter host.
//
// Scans every static/dynamic import in the pinned converter package and in
// herdsman, then checks it against the `builtins` table in
// crates/converter-runtime/assets/bootstrap.js plus package self-imports that
// the host's `packagePath` resolves. Any other bare specifier is reported.
//
// Usage:
//   node tools/builtins-coverage/scan.mjs \
//     --converters <.../zigbee-herdsman-converters/dist> \
//     --herdsman <.../zigbee-herdsman/dist> \
//     --out target/builtins-coverage.json --md target/builtins-coverage.md
//   node tools/builtins-coverage/scan.mjs --check tools/builtins-coverage/baseline.json

import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, "../..");

function arg(name, fallback) {
  const index = process.argv.indexOf(`--${name}`);
  return index >= 0 ? process.argv[index + 1] : fallback;
}
function has(name) {
  return process.argv.includes(`--${name}`);
}

const pin = "zigbee-herdsman-converters@26.125.0_supports-color@7.2.0";
const zhPin = "zigbee-herdsman@11.2.0_supports-color@7.2.0";
const packageArg = arg("package", "");
const converters = path.resolve(
  packageArg
    ? path.join(packageArg, "dist")
    : arg(
        "converters",
        path.join(repo, `.upstream/zigbee2mqtt/node_modules/.pnpm/${pin}/node_modules/zigbee-herdsman-converters/dist`),
      ),
);
const herdsman = path.resolve(
  packageArg
    ? path.join(packageArg, "../zigbee-herdsman/dist")
    : arg(
        "herdsman",
        path.join(repo, `.upstream/zigbee2mqtt/node_modules/.pnpm/${zhPin}/node_modules/zigbee-herdsman/dist`),
      ),
);
const bootstrap = path.resolve(
  arg("bootstrap", path.join(repo, "crates/converter-runtime/assets/bootstrap.js")),
);
const outPath = path.resolve(arg("out", path.join(repo, "target/builtins-coverage.json")));
const mdPath = arg("md", path.join(repo, "target/builtins-coverage.md"));
const checkPath = arg("check", "");
const writeBaseline = arg("write-baseline", "");

const babelCandidates = [
  arg("babel-parser", ""),
  path.join(repo, `.upstream/zigbee2mqtt/node_modules/.pnpm/@babel+parser@7.29.8/node_modules/@babel/parser`),
  path.join(repo, "tools/artifact-generator/node_modules/@babel/parser"),
  path.join(repo, ".github/ci/node_modules/@babel/parser"),
];
const babelPath = babelCandidates.find((candidate) => candidate && fs.existsSync(candidate));
if (!babelPath) {
  console.error("builtins-coverage: @babel/parser not found");
  process.exit(2);
}
const parser = require(path.resolve(babelPath));

function walk(node, visit) {
  if (!node || typeof node !== "object") return;
  if (typeof node.type === "string") visit(node);
  for (const [key, value] of Object.entries(node)) {
    if (key === "loc" || key === "start" || key === "end") continue;
    if (Array.isArray(value)) for (const item of value) walk(item, visit);
    else if (value && typeof value === "object") walk(value, visit);
  }
}

function filesUnder(directory) {
  const files = [];
  for (const entry of fs.readdirSync(directory, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
    const full = path.join(directory, entry.name);
    if (entry.isDirectory()) files.push(...filesUnder(full));
    else if (entry.name.endsWith(".js")) files.push(full);
  }
  return files;
}

// Builtins are the keys of `var builtins = { ... }` in bootstrap.js.
const builtins = new Set();
const bootstrapAst = parser.parse(fs.readFileSync(bootstrap, "utf8"), { sourceType: "unambiguous" });
walk(bootstrapAst, (node) => {
  if (node.type !== "VariableDeclarator" || node.id?.name !== "builtins") return;
  for (const property of node.init?.properties || []) {
    const key = property.key?.value ?? property.key?.name;
    if (typeof key === "string") builtins.add(key);
  }
});

function resolvesSelf(spec, file) {
  // Mirrors bootstrap.js `packagePath`: converters self-imports map to
  // <root>/dist/..., herdsman imports map to <herdsman root>/...
  if (spec === "zigbee-herdsman-converters") return true;
  if (spec.startsWith("zigbee-herdsman-converters/")) {
    // `converters` points at the package `dist`, which is the artifact root
    // content for self-imports.
    const target = path.join(converters, spec.slice("zigbee-herdsman-converters/".length));
    return fs.existsSync(target) || fs.existsSync(`${target}.js`) || fs.existsSync(path.join(target, "index.js"));
  }
  if (spec === "zigbee-herdsman") return true;
  if (spec.startsWith("zigbee-herdsman/")) {
    const target = path.join(path.dirname(herdsman), spec.slice("zigbee-herdsman/".length));
    return fs.existsSync(target) || fs.existsSync(`${target}.js`) || fs.existsSync(path.join(target, "index.js"));
  }
  return false;
}

const specs = new Map();
function add(spec, file, dynamic) {
  if (spec.startsWith(".") || spec.startsWith("/")) return;
  let entry = specs.get(spec);
  if (!entry) {
    entry = { spec, count: 0, dynamic: false, examples: [], dirs: new Set() };
    specs.set(spec, entry);
  }
  entry.count += 1;
  entry.dynamic ||= dynamic;
  if (entry.examples.length < 3) entry.examples.push(`${path.relative(repo, file)}:${lineOf(file, spec)}`);
  entry.dirs.add(path.relative(repo, path.dirname(file)).split(path.sep).slice(0, 4).join("/"));
}

// Line lookup is only for examples; AST nodes carry the real location.
const fileLines = new Map();
function lineOf(file, spec) {
  if (!fileLines.has(file)) fileLines.set(file, fs.readFileSync(file, "utf8").split("\n"));
  const lines = fileLines.get(file);
  for (let index = 0; index < lines.length; index++) {
    if (lines[index].includes(`"${spec}"`) || lines[index].includes(`'${spec}'`)) return index + 1;
  }
  return 0;
}

for (const file of [...filesUnder(converters), ...filesUnder(herdsman)]) {
  let ast;
  try {
    ast = parser.parse(fs.readFileSync(file, "utf8"), { sourceType: "unambiguous", errorRecovery: true });
  } catch (error) {
    console.error(`builtins-coverage: parse failed ${path.relative(repo, file)}: ${error.message}`);
    continue;
  }
  walk(ast, (node) => {
    if (node.type === "ImportDeclaration" && typeof node.source?.value === "string") add(node.source.value, file, false);
    if (node.type === "ExportNamedDeclaration" && typeof node.source?.value === "string") add(node.source.value, file, false);
    if (node.type === "ExportAllDeclaration" && typeof node.source?.value === "string") add(node.source.value, file, false);
    if (node.type === "ImportExpression" && typeof node.source?.value === "string") add(node.source.value, file, true);
    if (
      node.type === "CallExpression" &&
      node.callee?.type === "Identifier" &&
      node.callee.name === "require" &&
      node.arguments?.[0]?.type === "StringLiteral"
    ) {
      add(node.arguments[0].value, file, false);
    }
  });
}

const missing = {};
for (const entry of specs.values()) {
  if (builtins.has(entry.spec) || resolvesSelf(entry.spec, entry.spec)) continue;
  missing[entry.spec] = {
    count: entry.count,
    dynamic: entry.dynamic,
    examples: entry.examples,
    dirs: [...entry.dirs].sort(),
  };
}

const resolved = [...specs.values()].filter((entry) => !missing[entry.spec]).length;
const report = {
  format: "z2m-builtins-coverage/1",
  bootstrap: path.relative(repo, bootstrap),
  converters: path.relative(repo, converters),
  herdsman: path.relative(repo, herdsman),
  counts: {
    builtins: builtins.size,
    specifiers: specs.size,
    resolved,
    missing: Object.keys(missing).length,
    files: filesUnder(converters).length + filesUnder(herdsman).length,
  },
  missing,
};
fs.mkdirSync(path.dirname(outPath), { recursive: true });
fs.writeFileSync(outPath, `${JSON.stringify(report, null, 2)}\n`);

const md = [
  "# Node builtin/module coverage",
  "",
  `Host builtins: ${builtins.size}; distinct specifiers: ${specs.size}; unresolved: ${Object.keys(missing).length}.`,
  "",
  "## Unresolved imports",
  "",
];
for (const [spec, entry] of Object.entries(missing)) {
  md.push(`- \`${spec}\` — ${entry.count} import(s), ${entry.examples.join(", ")}`);
}
fs.mkdirSync(path.dirname(mdPath), { recursive: true });
fs.writeFileSync(mdPath, `${md.join("\n")}\n`);

if (writeBaseline) {
  const baseline = { format: "z2m-builtins-baseline/1", missing: {} };
  for (const [spec, entry] of Object.entries(missing)) {
    baseline.missing[spec] = {
      reason: "herdsman adapter/controller JS is not loaded by the converter host; converter package imports are shimmed",
      examples: entry.examples,
    };
  }
  fs.mkdirSync(path.dirname(path.resolve(writeBaseline)), { recursive: true });
  fs.writeFileSync(path.resolve(writeBaseline), `${JSON.stringify(baseline, null, 2)}\n`);
  console.log(`builtins baseline: ${writeBaseline} (${Object.keys(baseline.missing).length} entries)`);
}

if (checkPath) {
  const baseline = JSON.parse(fs.readFileSync(path.resolve(checkPath), "utf8"));
  const known = baseline.missing || {};
  const added = Object.keys(missing).filter((spec) => !known[spec]);
  const stale = Object.keys(known).filter((spec) => !missing[spec]);
  if (added.length) {
    console.error(`builtins coverage: ${added.length} new unresolved import(s):`);
    for (const spec of added) console.error(`  ${spec}`);
    process.exit(1);
  }
  if (stale.length) console.log(`builtins coverage: ${stale.length} stale baseline entr${stale.length === 1 ? "y" : "ies"}`);
  console.log("builtins coverage baseline is current");
}

console.log(`builtins coverage: ${resolved}/${specs.size} specifiers resolved (${Object.keys(missing).length} missing)`);
console.log(`report: ${outPath}`);
