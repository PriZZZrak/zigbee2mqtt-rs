// Static converter host-API coverage scanner.
//
// Parses the packaged zigbee-herdsman-converters JavaScript and records calls
// and property reads on host objects (device/endpoint/entity/msg.device/...).
// It compares them with tools/host-api/inventory.json, which mirrors the
// QuickJS shims and transport operations. This is a checklist, not a proof of
// parity; see docs/host-api-coverage.md.

import {readdirSync, readFileSync, writeFileSync, mkdirSync} from "node:fs";
import {createRequire} from "node:module";
import {dirname, join, relative, resolve} from "node:path";
import {fileURLToPath} from "node:url";

function arg(name, fallback) {
    const index = process.argv.indexOf(name);
    return index >= 0 ? process.argv[index + 1] : fallback;
}
const root = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const fromRoot = (value) => (value ? resolve(root, value) : value);
const packageRoot = fromRoot(
    arg("--package", ".upstream/zigbee2mqtt/node_modules/zigbee-herdsman-converters"),
);
const inventoryPath = fromRoot(arg("--inventory", "tools/host-api/inventory.json"));
const outPath = fromRoot(arg("--out", "target/host-api-coverage.json"));
const mdPath = fromRoot(arg("--md", ""));
const checkPath = fromRoot(arg("--check", ""));
const baselinePath = fromRoot(arg("--write-baseline", ""));
const babelPath = fromRoot(arg("--babel-parser", process.env.BABEL_PARSER || ""));

function parser() {
    if (babelPath) return createRequire(import.meta.url)(babelPath);
    try {
        const requireFrom = createRequire(join(packageRoot, "package.json"));
        return requireFrom("@babel/parser");
    } catch {
        // pnpm keeps the parser in the virtual store rather than linking it
        // into the converters package.
        const store = join(root, ".upstream/zigbee2mqtt/node_modules/.pnpm");
        const directory = readdirSync(store).find((name) => name.startsWith("@babel+parser@"));
        if (directory) {
            return createRequire(import.meta.url)(
                join(store, directory, "node_modules/@babel/parser"),
            );
        }
        throw new Error("AST parser unavailable: pass --babel-parser /path/to/@babel/parser");
    }
}
const babel = parser();

const inventory = JSON.parse(readFileSync(inventoryPath, "utf8"));
const ignored = new Set([
    ...(inventory.ignore?.methods ?? []),
    ...(inventory.ignore?.properties ?? []),
]);
const unsupported = new Set();
for (const [receiver, names] of Object.entries(inventory.unsupported ?? {})) {
    if (receiver === "reason" || !Array.isArray(names)) continue;
    for (const name of names) unsupported.add(`${receiver}.${name}`);
}
const implemented = {
    device: new Set(inventory.device.methods),
    endpoint: new Set(inventory.endpoint.methods),
};
const implementedProperties = {
    device: new Set(inventory.device.properties),
    endpoint: new Set(inventory.endpoint.properties),
};

const directNames = new Map([
    ["device", "device"],
    ["endpoint", "endpoint"],
    ["coordinator", "device"],
    ["coordinatorEndpoint", "endpoint"],
    ["entity", "entity"],
]);

// Standard JavaScript object/array members are not part of the converter host
// API even when they appear on a host receiver.
const IGNORED_MEMBERS = new Set([
    "toString", "valueOf", "toLocaleString", "hasOwnProperty", "isPrototypeOf",
    "propertyIsEnumerable", "then", "catch", "finally", "map", "filter", "forEach",
    "some", "every", "reduce", "reduceRight", "push", "pop", "shift", "unshift",
    "slice", "splice", "concat", "join", "sort", "reverse", "indexOf", "lastIndexOf",
    "includes", "find", "findIndex", "keys", "values", "entries", "length", "constructor",
]);

function memberPath(node) {
    const path = [];
    let current = node;
    while (current?.type === "MemberExpression" || current?.type === "OptionalMemberExpression") {
        if (current.computed) return null;
        if (current.property.type !== "Identifier") return null;
        path.unshift(current.property.name);
        current = current.object;
    }
    if (current?.type !== "Identifier") return null;
    path.unshift(current.name);
    return path;
}

function unwrap(node) {
    if (!node) return node;
    if (node.type === "ChainExpression") return unwrap(node.expression);
    if (node.type === "TSAsExpression" || node.type === "TSNonNullExpression" || node.type === "ParenthesizedExpression") {
        return unwrap(node.expression);
    }
    return node;
}

function hostKind(expression, aliases) {
    const node = unwrap(expression);
    if (!node) return null;

    if (node.type === "Identifier") {
        return aliases.get(node.name) ?? directNames.get(node.name) ?? null;
    }

    if (node.type === "CallExpression" || node.type === "OptionalCallExpression") {
        const callee = unwrap(node.callee);
        if (callee?.type === "MemberExpression" && !callee.computed && callee.property.type === "Identifier") {
            const objectKind = hostKind(callee.object, aliases);
            if (objectKind === "device" && callee.property.name === "getEndpoint") return "endpoint";
            if (objectKind === "endpoint" && callee.property.name === "getDevice") return "device";
        }
        return null;
    }

    if (node.type === "MemberExpression" || node.type === "OptionalMemberExpression") {
        const path = memberPath(node);
        if (path) {
            const joined = path.join(".");
            if (["msg.device", "meta.device", "event.data.device", "data.device"].includes(joined)) return "device";
            if (["msg.endpoint", "meta.endpoint", "event.data.endpoint", "data.endpoint"].includes(joined)) return "endpoint";
            if (joined.endsWith(".device")) return "device";
            if (joined.endsWith(".endpoint")) return "endpoint";
        }
        // `device.endpoints[0]`
        if (node.computed) {
            const target = unwrap(node.object);
            if (target?.type === "MemberExpression" && !target.computed && target.property?.type === "Identifier") {
                if (hostKind(target.object, aliases) === "device" && target.property.name === "endpoints") {
                    return "endpoint";
                }
            }
        }
        return null;
    }

    return null;
}

function walk(node, parent, aliases, visit) {
    if (!node || typeof node !== "object") return;
    if (Array.isArray(node)) {
        for (const child of node) walk(child, parent, aliases, visit);
        return;
    }
    if (typeof node.type !== "string") return;
    const nextAliases = aliases;
    if (node.type === "VariableDeclarator" && node.id?.type === "Identifier" && node.init) {
        const kind = hostKind(node.init, aliases);
        if (kind && kind !== "entity") nextAliases.set(node.id.name, kind);
    }
    visit(node, parent, nextAliases);
    for (const [key, value] of Object.entries(node)) {
        if (
            [
                "loc",
                "start",
                "end",
                "extra",
                "comments",
                "leadingComments",
                "trailingComments",
                "innerComments",
                "tokens",
                "errors",
            ].includes(key)
        ) {
            continue;
        }
        if (value && typeof value === "object") walk(value, node, nextAliases, visit);
    }
}

function listFiles(directory) {
    const result = [];
    for (const entry of readdirSync(directory, {withFileTypes: true})) {
        const path = join(directory, entry.name);
        if (entry.isDirectory()) result.push(...listFiles(path));
        else if (entry.isFile() && entry.name.endsWith(".js") && entry.name !== "index.js") result.push(path);
    }
    return result.sort();
}

const methods = new Map();
const properties = new Map();
const dynamic = [];
const parseErrors = [];

function bump(map, key, file, line) {
    let entry = map.get(key);
    if (!entry) {
        entry = {calls: 0, files: new Map(), examples: []};
        map.set(key, entry);
    }
    entry.calls += 1;
    entry.files.set(file, (entry.files.get(file) ?? 0) + 1);
    if (entry.examples.length < 3 && !entry.examples.some((item) => item.file === file && item.line === line)) {
        entry.examples.push({file, line});
    }
}

function implementedFor(receiver, name, table) {
    if (receiver === "device" || receiver === "endpoint") return table[receiver].has(name);
    if (receiver === "entity") return table.device.has(name) || table.endpoint.has(name);
    return false;
}

for (const base of ["devices", "lib", "converters"]) {
    const directory = join(packageRoot, "dist", base);
    let files;
    try {
        files = listFiles(directory);
    } catch {
        continue;
    }
    for (const file of files) {
        const source = readFileSync(file, "utf8");
        let ast;
        try {
            ast = babel.parse(source, {sourceType: "unambiguous", errorRecovery: false});
        } catch (error) {
            parseErrors.push({file: relative(root, file), error: String(error.message)});
            continue;
        }
        const aliases = new Map();
        walk(ast, null, aliases, (node, parent, scope) => {
            if (node.type === "CallExpression" || node.type === "OptionalCallExpression") {
                const callee = unwrap(node.callee);
                if (callee?.type === "MemberExpression" || callee?.type === "OptionalMemberExpression") {
                    const receiver = hostKind(callee.object, scope);
                    if (callee.computed) {
                        if (receiver) dynamic.push({receiver, file: relative(root, file), line: node.loc?.start.line ?? 0});
                        return;
                    }
                    if (callee.property?.type !== "Identifier") return;
                    if (receiver && !IGNORED_MEMBERS.has(callee.property.name)) {
                        bump(
                            methods,
                            `${receiver}.${callee.property.name}`,
                            relative(root, file),
                            node.loc?.start.line ?? 0,
                        );
                    }
                }
                return;
            }
            if (node.type !== "MemberExpression" && node.type !== "OptionalMemberExpression") return;
            if (parent?.type === "CallExpression" || parent?.type === "OptionalCallExpression") {
                if (unwrap(parent.callee) === node) return;
            }
            const receiver = hostKind(node.object, scope);
            if (!receiver || node.computed || node.property?.type !== "Identifier") return;
            if (IGNORED_MEMBERS.has(node.property.name)) return;
            // `entity` is a union in converters; property reads on it are too
            // ambiguous to classify (Group members, Lumi internals, ...).
            if (receiver === "entity") return;
            // A method passed by reference (e.g. `entity.read`) is a method
            // reference, not a missing property.
            if (implemented.device.has(node.property.name) || implemented.endpoint.has(node.property.name)) {
                return;
            }
            bump(
                properties,
                `${receiver}.${node.property.name}`,
                relative(root, file),
                node.loc?.start.line ?? 0,
            );
        });
    }
}

function serialize(map, table) {
    return [...map.entries()]
        .map(([key, entry]) => {
            const [receiver, ...rest] = key.split(".");
            const name = rest.join(".");
            const implemented = implementedFor(receiver, name, table);
            const status = implemented
                ? "implemented"
                : unsupported.has(`${receiver}.${name}`)
                  ? "unsupported"
                  : "missing";
            return {
                receiver,
                name,
                calls: entry.calls,
                implemented,
                status,
                files: [...entry.files.entries()]
                    .sort((a, b) => b[1] - a[1])
                    .map(([file, count]) => ({file, count})),
                examples: entry.examples,
            };
        })
        .sort((a, b) => b.calls - a.calls || a.receiver.localeCompare(b.receiver) || a.name.localeCompare(b.name));
}

const methodReport = serialize(methods, implemented).filter(
    (entry) => !ignored.has(`${entry.receiver}.${entry.name}`),
);
const propertyReport = serialize(properties, implementedProperties).filter(
    (entry) => !ignored.has(`${entry.receiver}.${entry.name}`),
);
const missing = methodReport.filter((entry) => entry.status === "missing");
const missingProperties = propertyReport.filter((entry) => entry.status === "missing");
const unsupportedMethods = methodReport.filter((entry) => entry.status === "unsupported");
const unsupportedProperties = propertyReport.filter((entry) => entry.status === "unsupported");

const report = {
    format: "z2m-host-api-coverage/1",
    package: relative(root, packageRoot),
    inventory: relative(root, inventoryPath),
    summary: {
        methodCalls: methodReport.reduce((sum, entry) => sum + entry.calls, 0),
        distinctMethods: methodReport.length,
        implementedMethods: methodReport.filter((entry) => entry.implemented).length,
        missingMethods: missing.length,
        unsupportedMethods: unsupportedMethods.length,
        dynamicCalls: dynamic.length,
        propertyReads: propertyReport.reduce((sum, entry) => sum + entry.calls, 0),
        distinctProperties: propertyReport.length,
        missingProperties: missingProperties.length,
        unsupportedProperties: unsupportedProperties.length,
        parseErrors: parseErrors.length,
    },
    methods: methodReport,
    properties: propertyReport,
    missing,
    missingProperties,
    unsupported: [...unsupportedMethods, ...unsupportedProperties],
    dynamic,
    parseErrors,
};

mkdirSync(dirname(outPath), {recursive: true});
writeFileSync(outPath, `${JSON.stringify(report, null, 2)}\n`);

function markdown() {
    const lines = [];
    lines.push("# Converter host API coverage", "");
    lines.push(`Package: \`${report.package}\``);
    lines.push("");
    lines.push("| metric | value |");
    lines.push("|---|---:|");
    for (const [key, value] of Object.entries(report.summary)) lines.push(`| ${key} | ${value} |`);
    lines.push("");
    lines.push("## Missing methods");
    lines.push("");
    lines.push("| receiver | method | calls | example |");
    lines.push("|---|---|---:|---|");
    for (const entry of missing.slice(0, 80)) {
        const example = entry.examples[0] ? `\`${entry.examples[0].file}:${entry.examples[0].line}\`` : "";
        lines.push(`| ${entry.receiver} | \`${entry.name}\` | ${entry.calls} | ${example} |`);
    }
    lines.push("");
    lines.push("## Explicitly unsupported");
    lines.push("");
    lines.push("| receiver | name | calls | reason |");
    lines.push("|---|---|---:|---|");
    for (const entry of [...unsupportedMethods, ...unsupportedProperties]) {
        lines.push(`| ${entry.receiver} | \`${entry.name}\` | ${entry.calls} | ${inventory.unsupported?.reason ?? ""} |`);
    }
    lines.push("");
    lines.push("## Missing properties");
    lines.push("");
    lines.push("| receiver | property | reads | example |");
    lines.push("|---|---|---:|---|");
    for (const entry of missingProperties.slice(0, 80)) {
        const example = entry.examples[0] ? `\`${entry.examples[0].file}:${entry.examples[0].line}\`` : "";
        lines.push(`| ${entry.receiver} | \`${entry.name}\` | ${entry.calls} | ${example} |`);
    }
    lines.push("");
    lines.push("## Dynamic calls");
    lines.push("");
    lines.push(`${dynamic.length} computed host member calls could not be resolved statically.`);
    return `${lines.join("\n")}\n`;
}
if (mdPath) {
    mkdirSync(dirname(mdPath), {recursive: true});
    writeFileSync(mdPath, markdown());
}

const baselineEntries = [...missing, ...missingProperties].map((entry) => ({
    receiver: entry.receiver,
    name: entry.name,
}));
if (baselinePath) {
    mkdirSync(dirname(baselinePath), {recursive: true});
    writeFileSync(
        baselinePath,
        `${JSON.stringify({format: "z2m-host-api-baseline/1", missing: baselineEntries}, null, 2)}\n`,
    );
    console.log(`baseline: ${baselinePath}`);
}

if (checkPath) {
    const baseline = JSON.parse(readFileSync(checkPath, "utf8"));
    const known = new Set((baseline.missing ?? []).map((entry) => `${entry.receiver}.${entry.name}`));
    const added = baselineEntries.filter((entry) => !known.has(`${entry.receiver}.${entry.name}`));
    if (added.length) {
        console.error(`new missing host methods/properties (${added.length}):`);
        for (const entry of added) {
            const detail = missing.find((item) => item.receiver === entry.receiver && item.name === entry.name)
                ?? missingProperties.find((item) => item.receiver === entry.receiver && item.name === entry.name);
            console.error(`  ${entry.receiver}.${entry.name} (${detail?.calls ?? 0} calls)`);
        }
        process.exitCode = 1;
    } else {
        console.log("host API baseline is current");
    }
}

console.log(
    `host API: ${report.summary.distinctMethods} methods, ${report.summary.missingMethods} missing; ` +
        `${report.summary.distinctProperties} properties, ${report.summary.missingProperties} missing; ` +
        `${report.summary.dynamicCalls} dynamic; ${report.summary.parseErrors} parse errors`,
);
console.log(`report: ${outPath}`);
