// Compare upstream HomeAssistant `discover()` output with retained Rust
// discovery.
//
// Usage:
//   node tools/virtual-node/homeassistant-compare.mjs node-ha.json retained.txt [--json]
//
// `retained.txt` is `mosquitto_sub -v -t 'homeassistant/#'` output. Every
// upstream topic must exist in Rust with byte-equivalent JSON after key
// ordering is normalised. Rust-only `linkquality`/`last_seen` entities are
// reported as known extras; any other extra entity is a difference.

import {readFileSync} from "node:fs";

const nodePath = process.argv[2];
const retainedPath = process.argv[3];
if (!nodePath || !retainedPath) {
    console.error("usage: homeassistant-compare.mjs node-ha.json retained.txt [--json]");
    process.exit(2);
}
const oracle = JSON.parse(readFileSync(nodePath, "utf8"));
const retained = new Map();
for (const line of readFileSync(retainedPath, "utf8").split("\n")) {
    const index = line.indexOf(" ");
    if (index < 0) continue;
    const topic = line.slice(0, index);
    const payload = line.slice(index + 1);
    if (!topic.startsWith("homeassistant/") || !topic.endsWith("/config")) continue;
    try {
        retained.set(topic, JSON.parse(payload));
    } catch {
        // A non-JSON retained payload is reported as a missing config below.
    }
}
const ignoredExtra = new Set(["linkquality", "last_seen"]);
const report = {format: "z2m-homeassistant-diff/2", compared: 0, missing: [], extra: [], mismatches: []};

function walk(expected, actual, path, context, wantedOnly) {
    if (wantedOnly) {
        // Only compare keys the upstream oracle actually set.
        const keys = new Set([...Object.keys(expected ?? {}), ...Object.keys(actual ?? {})]);
        for (const key of keys) {
            if (!(key in (expected ?? {}))) continue;
            walk(expected[key], actual?.[key], `${path}.${key}`, context, false);
        }
        return;
    }
    if (JSON.stringify(expected) === JSON.stringify(actual)) return;
    const isObject = (value) => value && typeof value === "object" && !Array.isArray(value);
    if (isObject(expected) && isObject(actual)) {
        const keys = new Set([...Object.keys(expected), ...Object.keys(actual)]);
        for (const key of keys) walk(expected[key], actual[key], `${path}.${key}`, context, false);
        return;
    }
    report.mismatches.push({...context, field: path.replace(/^\./, ""), node: expected ?? null, rust: actual ?? null});
}

for (const [ieee, device] of Object.entries(oracle.devices)) {
    const expectedTopics = new Set();
    for (const entry of device.configs) {
        const topic = `homeassistant/${entry.topic}`;
        expectedTopics.add(topic);
        const actual = retained.get(topic);
        if (!actual) {
            report.missing.push({ieee, topic});
            continue;
        }
        report.compared += 1;
        const objectId = topic.split("/")[3] ?? "";
        walk(entry.payload, actual, "", {ieee, topic, object_id: objectId}, false);
    }
    for (const topic of retained.keys()) {
        if (!topic.includes(`/${ieee}/`) || expectedTopics.has(topic)) continue;
        const objectId = topic.split("/")[3] ?? "";
        const payload = retained.get(topic);
        const item = {ieee, topic, object_id: objectId, name: payload?.name ?? null};
        if (ignoredExtra.has(objectId)) report.extra.push({...item, ignored: true});
        else report.extra.push({...item, ignored: false});
    }
}
report.verdict =
    report.missing.length === 0 &&
    report.mismatches.length === 0 &&
    report.extra.every((entry) => entry.ignored)
        ? "MATCH"
        : "DIFF";
if (!process.argv.includes("--json")) {
    console.log(JSON.stringify(report, null, 2));
} else {
    console.log(
        `${report.verdict}: compared=${report.compared} missing=${report.missing.length} ` +
            `mismatches=${report.mismatches.length} ` +
            `extra=${report.extra.filter((entry) => !entry.ignored).length}`,
    );
    for (const item of report.mismatches.slice(0, 40)) {
        console.log(
            `${item.topic} ${item.field}: node=${JSON.stringify(item.node)} rust=${JSON.stringify(item.rust)}`,
        );
    }
}
process.exitCode = report.verdict === "MATCH" ? 0 : 1;
