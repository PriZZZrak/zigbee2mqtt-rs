#!/usr/bin/env node
// Static ZCL catalog coverage for the pinned converter catalog.
//
// The host API scanner proves the JS shims exist; this scanner proves that the
// cluster/attribute/command/data-type names the converters pass to those shims
// exist in the Rust catalog. It is intentionally conservative: it only records
// members used at runtime host-call sites, not arbitrary strings or modern
// extend helper configuration.
//
// Usage:
//   node tools/zcl-coverage/scan.mjs \
//     --converters .upstream/.../zigbee-herdsman-converters/dist \
//     --catalog crates/zigbee-apiarist/src/zspec/zcl/definition/clusters.json \
//     --datatypes crates/zigbee-apiarist/src/zspec/zcl/definition/enums.rs \
//     --out target/zcl-coverage.json --md target/zcl-coverage.md
//   node tools/zcl-coverage/scan.mjs --check tools/zcl-coverage/baseline.json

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

const packageArg = arg("package", "");
const converters = path.resolve(
  packageArg
    ? path.join(packageArg, "dist")
    : arg(
        "converters",
        path.join(
          repo,
          ".upstream/zigbee2mqtt/node_modules/.pnpm/zigbee-herdsman-converters@26.125.0_supports-color@7.2.0/node_modules/zigbee-herdsman-converters/dist",
        ),
      ),
);
const catalogPath = path.resolve(
  arg("catalog", path.join(repo, "crates/zigbee-apiarist/src/zspec/zcl/definition/clusters.json")),
);
const datatypesPath = path.resolve(
  arg("datatypes", path.join(repo, "crates/zigbee-apiarist/src/zspec/zcl/definition/enums.rs")),
);
const outPath = path.resolve(arg("out", path.join(repo, "target/zcl-coverage.json")));
const mdPath = arg("md", path.join(repo, "target/zcl-coverage.md"));
const checkPath = arg("check", "");
const writeBaseline = arg("write-baseline", "");

const babelCandidates = [
  arg("babel-parser", ""),
  path.join(repo, ".upstream/zigbee2mqtt/node_modules/.pnpm/@babel+parser@7.29.8/node_modules/@babel/parser"),
  path.join(repo, "tools/artifact-generator/node_modules/@babel/parser"),
  path.join(repo, ".github/ci/node_modules/@babel/parser"),
];
const babelPath = babelCandidates.find((candidate) => fs.existsSync(candidate));
if (!babelPath) {
  console.error("zcl-coverage: @babel/parser not found (run npm ci in tools/artifact-generator or .github/ci)");
  process.exit(2);
}
const parser = require(path.resolve(babelPath));

const catalog = JSON.parse(fs.readFileSync(catalogPath, "utf8"));
const dataTypeIds = new Set();
const enums = fs.readFileSync(datatypesPath, "utf8");
for (const match of enums.matchAll(/^\s*([A-Z][A-Z0-9_]*)\s*=\s*0x([0-9a-fA-F]+)/gm)) {
  dataTypeIds.add(parseInt(match[2], 16));
}

const clusterByName = new Map();
const clusterIds = new Map();
for (const [name, cluster] of Object.entries(catalog)) {
  clusterByName.set(name, cluster);
  if (cluster.ID !== undefined) clusterIds.set(cluster.ID, name);
}

const RECEIVER = /endpoint|entity|^ep\d*$/i;

const HOST_METHODS = new Set([
  "read",
  "write",
  "command",
  "commandResponse",
  "defaultResponse",
  "bind",
  "unbind",
  "configureReporting",
  "report",
  "zclCommand",
  "zclCommandBroadcast",
  "readReportingConfig",
  "saveClusterAttributeKeyValue",
  "supportsInputCluster",
  "supportsOutputCluster",
  "getCluster",
  "addBinding",
]);
const COMMAND_METHODS = new Set([
  "command",
  "commandResponse",
  "defaultResponse",
  "zclCommand",
  "zclCommandBroadcast",
]);
const ATTRIBUTE_ARRAY_METHODS = new Set(["read", "readReportingConfig"]);
const ATTRIBUTE_OBJECT_METHODS = new Set(["write", "saveClusterAttributeKeyValue"]);
const CUSTOM_CLUSTER_METHODS = new Set(["addCustomCluster", "deviceAddCustomCluster"]);

function walk(node, visit) {
  if (!node || typeof node !== "object") return;
  if (typeof node.type === "string") visit(node);
  for (const [key, value] of Object.entries(node)) {
    if (key === "loc" || key === "start" || key === "end") continue;
    if (Array.isArray(value)) {
      for (const item of value) walk(item, visit);
    } else if (value && typeof value === "object") {
      walk(value, visit);
    }
  }
}

function literal(node, constants) {
  if (!node) return undefined;
  if (node.type === "StringLiteral") return node.value;
  if (node.type === "NumericLiteral") return node.value;
  if (node.type === "Identifier" && constants.has(node.name)) return constants.get(node.name);
  if (node.type === "TemplateLiteral" && node.expressions.length === 0) {
    return node.quasis.map((quasi) => quasi.value.cooked).join("");
  }
  return undefined;
}

function lineOf(node) {
  return node && node.loc ? node.loc.start.line : 0;
}

function objectLabel(node) {
  if (!node) return "";
  if (node.type === "Identifier") return node.name;
  if (node.type === "MemberExpression") {
    const property = node.computed ? literal(node.property, new Map()) ?? "" : node.property?.name ?? "";
    return `${objectLabel(node.object)}.${property}`;
  }
  if (node.type === "CallExpression") return objectLabel(node.callee);
  return "";
}

function calleeName(node) {
  if (!node) return undefined;
  if (node.type === "MemberExpression") return node.property?.name;
  if (node.type === "Identifier") return node.name;
  if (node.type === "SequenceExpression") return calleeName(node.expressions?.[node.expressions.length - 1]);
  return undefined;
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

const files = filesUnder(converters);
const customClusters = new Set();
const customClusterIds = new Map();
const customAttributes = new Set(); // `${clusterId}:${attributeId}`
const records = new Map(); // key -> { kind, cluster, member, count, examples, custom }

function record(kind, cluster, member, file, line, custom = false) {
  const key = `${kind}\u0000${cluster}\u0000${member ?? ""}`;
  let entry = records.get(key);
  if (!entry) {
    entry = { kind, cluster, member, count: 0, examples: [], custom };
    records.set(key, entry);
  }
  entry.count += 1;
  if (entry.examples.length < 3) entry.examples.push(`${path.relative(repo, file)}:${line}`);
}

// First pass: collect literal custom-cluster registrations and constants.
const parsed = [];
for (const file of files) {
  let ast;
  try {
    ast = parser.parse(fs.readFileSync(file, "utf8"), {
      sourceType: "unambiguous",
      errorRecovery: true,
      plugins: [],
    });
  } catch (error) {
    console.error(`zcl-coverage: parse failed ${file}: ${error.message}`);
    continue;
  }
  const constants = new Map();
  walk(ast, (node) => {
    if (node.type === "VariableDeclarator" && node.id?.type === "Identifier") {
      const value = literal(node.init, constants);
      if (typeof value === "string" || typeof value === "number") constants.set(node.id.name, value);
    }
    if (node.type === "CallExpression") {
      const method = calleeName(node.callee);
      if (CUSTOM_CLUSTER_METHODS.has(method)) {
        const value = literal(node.arguments?.[0], constants);
        if (typeof value === "string") customClusters.add(value);
        const definition = node.arguments?.[1];
        if (definition?.type === "ObjectExpression") {
          const fields = new Map();
          for (const property of definition.properties || []) {
            if (property.type === "ObjectProperty" && property.key?.name) fields.set(property.key.name, property.value);
          }
          const id = literal(fields.get("ID"), constants);
          if (typeof id === "number" && typeof value === "string") customClusterIds.set(id, value);
          for (const table of ["attributes", "commands", "commandsResponse"]) {
            const members = fields.get(table);
            if (members?.type !== "ObjectExpression") continue;
            for (const member of members.properties || []) {
              if (member.type !== "ObjectProperty" || member.value?.type !== "ObjectExpression") continue;
              for (const field of member.value.properties || []) {
                if (field.key?.name !== "ID") continue;
                const attributeId = literal(field.value, constants);
                if (typeof attributeId === "number" && typeof id === "number") {
                  customAttributes.add(`${id}:${attributeId}`);
                }
              }
            }
          }
        }
      }
    }
  });
  parsed.push({ file, ast, constants });
}

// Second pass: extract members used at host-call sites.
for (const { file, ast, constants } of parsed) {
  walk(ast, (node) => {
    if (node.type !== "CallExpression") return;
    const method = calleeName(node.callee);
    if (!HOST_METHODS.has(method)) return;
    const receiver = objectLabel(node.callee.object);
    if (!RECEIVER.test(receiver)) return;
    const args = node.arguments || [];
    let cluster;
    let command;
    if (method === "zclCommandBroadcast") {
      cluster = literal(args[2], constants);
      command = literal(args[3], constants);
    } else if (method === "defaultResponse") {
      cluster = literal(args[2], constants);
      command = literal(args[0], constants);
    } else {
      cluster = literal(args[0], constants);
      command = literal(args[1], constants);
    }
    if (cluster === undefined) return;
    const clusterKey = typeof cluster === "number" ? cluster : String(cluster);
    const custom = typeof cluster === "string" && customClusters.has(cluster);
    record("cluster", String(clusterKey), "", file, lineOf(node), custom);

    if (COMMAND_METHODS.has(method)) {
      if (command !== undefined) record("command", String(clusterKey), String(command), file, lineOf(node), custom);
    }
    if (ATTRIBUTE_ARRAY_METHODS.has(method) && args[1]?.type === "ArrayExpression") {
      for (const element of args[1].elements) {
        if (element?.type === "ObjectExpression") {
          for (const property of element.properties || []) {
            if (property.key?.name === "attribute") {
              const attribute = literal(property.value, constants);
              if (attribute !== undefined) {
                record("attribute", String(clusterKey), String(attribute), file, lineOf(property), custom);
              }
            }
          }
        } else {
          const attribute = literal(element, constants);
          if (attribute !== undefined) {
            record("attribute", String(clusterKey), String(attribute), file, lineOf(element), custom);
          }
        }
      }
    }
    if (ATTRIBUTE_OBJECT_METHODS.has(method) && args[1]?.type === "ObjectExpression") {
      for (const property of args[1].properties || []) {
        if (property.type !== "ObjectProperty") continue;
        const attribute = property.key?.name ?? literal(property.key, constants);
        if (attribute !== undefined) {
          record("attribute", String(clusterKey), String(attribute), file, lineOf(property), custom);
          if (property.value?.type === "ObjectExpression") {
            for (const inner of property.value.properties || []) {
              if (inner.key?.name === "type") {
                const type = literal(inner.value, constants);
                if (typeof type === "number") record("dataType", String(clusterKey), String(type), file, lineOf(inner), custom);
              }
            }
          }
        }
      }
    }
  });
}

function hasAttribute(cluster, member) {
  const attributes = cluster.attributes || {};
  if (Object.prototype.hasOwnProperty.call(attributes, member)) return true;
  const numeric = Number(member);
  if (Number.isNaN(numeric)) return false;
  return Object.values(attributes).some((attribute) => attribute && attribute.ID === numeric);
}
function hasCommand(cluster, member) {
  for (const table of [cluster.commands || {}, cluster.commandsResponse || {}]) {
    if (Object.prototype.hasOwnProperty.call(table, member)) return true;
    const numeric = Number(member);
    if (!Number.isNaN(numeric) && Object.values(table).some((command) => command && command.ID === numeric)) {
      return true;
    }
  }
  return false;
}

const missing = { clusters: {}, attributes: {}, commands: {}, dataTypes: {} };
const custom = { clusters: {}, attributes: {}, commands: {} };
function addTo(target, key, entry) {
  target[key] = { count: entry.count, examples: entry.examples };
}

for (const entry of records.values()) {
  const clusterKey =
    clusterByName.has(entry.cluster) ? entry.cluster : clusterIds.get(Number(entry.cluster));
  const cluster = clusterKey ? clusterByName.get(clusterKey) : undefined;
  const clusterName = entry.cluster;
  if (entry.kind === "cluster") {
    const customId = customClusterIds.get(Number(clusterName));
    if (!cluster && !entry.custom && !customClusters.has(clusterName) && !customId) {
      addTo(missing.clusters, clusterName, entry);
    } else {
      addTo(custom.clusters, customId || clusterName, entry);
    }
    continue;
  }
  if (!cluster || entry.custom) {
    addTo(entry.kind === "attribute" ? custom.attributes : entry.kind === "command" ? custom.commands : custom.attributes, `${clusterName}.${entry.member}`, entry);
    continue;
  }
  if (entry.kind === "attribute" && customAttributes.has(`${Number(clusterName)}:${Number(entry.member)}`)) {
    addTo(custom.attributes, `${clusterName}.${entry.member}`, entry);
    continue;
  }
  const key = `${cluster.name || clusterName}.${entry.member}`;
  if (entry.kind === "attribute" && !hasAttribute(cluster, entry.member)) addTo(missing.attributes, key, entry);
  else if (entry.kind === "command" && !hasCommand(cluster, entry.member)) addTo(missing.commands, key, entry);
  else if (entry.kind === "dataType" && !dataTypeIds.has(Number(entry.member))) addTo(missing.dataTypes, key, entry);
}

const counts = {
  files: files.length,
  clusters: [...records.values()].filter((entry) => entry.kind === "cluster").reduce((sum, entry) => sum + entry.count, 0),
  attributes: [...records.values()].filter((entry) => entry.kind === "attribute").reduce((sum, entry) => sum + entry.count, 0),
  commands: [...records.values()].filter((entry) => entry.kind === "command").reduce((sum, entry) => sum + entry.count, 0),
  dataTypes: [...records.values()].filter((entry) => entry.kind === "dataType").reduce((sum, entry) => sum + entry.count, 0),
  customClusters: customClusters.size,
  missingClusters: Object.keys(missing.clusters).length,
  missingAttributes: Object.keys(missing.attributes).length,
  missingCommands: Object.keys(missing.commands).length,
  missingDataTypes: Object.keys(missing.dataTypes).length,
};

const report = {
  format: "z2m-zcl-coverage/1",
  converters: path.relative(repo, converters),
  catalog: path.relative(repo, catalogPath),
  dataTypes: path.relative(repo, datatypesPath),
  counts,
  missing,
  custom,
};
fs.mkdirSync(path.dirname(outPath), { recursive: true });
fs.writeFileSync(outPath, `${JSON.stringify(report, null, 2)}\n`);

const md = [];
md.push("# ZCL catalog coverage", "");
md.push(`Files scanned: ${counts.files}; host-call references: ${counts.clusters} cluster, ${counts.attributes} attribute, ${counts.commands} command, ${counts.dataTypes} data type.`, "");
md.push(`Custom clusters registered at runtime: ${counts.customClusters}.`, "");
md.push("## Missing static catalog members", "");
for (const [kind, entries] of Object.entries(missing)) {
  md.push(`### ${kind} (${Object.keys(entries).length})`, "");
  for (const [key, entry] of Object.entries(entries)) {
    md.push(`- \`${key}\` — ${entry.count} call(s), e.g. ${entry.examples.join(", ")}`);
  }
  md.push("");
}
fs.mkdirSync(path.dirname(mdPath), { recursive: true });
fs.writeFileSync(mdPath, md.join("\n"));

if (writeBaseline) {
  const baseline = { format: "z2m-zcl-coverage-baseline/1", missing: {} };
  for (const [kind, entries] of Object.entries(missing)) {
    baseline.missing[kind] = {};
    for (const [key, entry] of Object.entries(entries)) {
      baseline.missing[kind][key] = {
        reason: "recorded 2026-12-06; manufacturer-specific or custom-registered member not present in the static catalog",
        examples: entry.examples,
      };
    }
  }
  fs.mkdirSync(path.dirname(path.resolve(writeBaseline)), { recursive: true });
  fs.writeFileSync(path.resolve(writeBaseline), `${JSON.stringify(baseline, null, 2)}\n`);
  console.log(`baseline: ${writeBaseline} (${Object.values(baseline.missing).reduce((n, entries) => n + Object.keys(entries).length, 0)} entries)`);
}

if (checkPath) {
  const baseline = JSON.parse(fs.readFileSync(path.resolve(checkPath), "utf8"));
  const known = baseline.missing || {};
  const added = [];
  const stale = [];
  for (const [kind, entries] of Object.entries(missing)) {
    for (const key of Object.keys(entries)) if (!known[kind]?.[key]) added.push(`${kind}:${key}`);
  }
  for (const [kind, entries] of Object.entries(known)) {
    for (const key of Object.keys(entries)) if (!missing[kind]?.[key]) stale.push(`${kind}:${key}`);
  }
  if (added.length) {
    console.error(`zcl coverage: ${added.length} new missing member(s):`);
    for (const key of added) console.error(`  ${key}`);
    process.exit(1);
  }
  if (stale.length) console.log(`zcl coverage: ${stale.length} stale baseline entr${stale.length === 1 ? "y" : "ies"} (no longer missing)`);
  console.log("zcl coverage baseline is current");
}

console.log(
  `zcl coverage: ${counts.missingClusters} clusters, ${counts.missingAttributes} attributes, ${counts.missingCommands} commands, ${counts.missingDataTypes} data types missing (${counts.customClusters} custom registered)`,
);
console.log(`report: ${outPath}`);
