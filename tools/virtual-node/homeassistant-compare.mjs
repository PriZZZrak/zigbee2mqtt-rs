// Compare upstream HomeAssistant getConfigs() with retained Rust discovery.
//
// Usage:
//   node tools/virtual-node/homeassistant-compare.mjs node-ha.json retained.txt
//
// retained.txt is `mosquitto_sub -v -t 'homeassistant/#'` output. Compares
// type/object_id, friendly name, command prefixes/postfixes and templates.
// Extra Rust-only last_seen/linkquality topics are reported but not fatal.

import {readFileSync} from "node:fs";

const nodePath = process.argv[2];
const retainedPath = process.argv[3];
if (!nodePath || !retainedPath) {
    console.error("usage: homeassistant-compare.mjs node-ha.json retained.txt");
    process.exit(2);
}
const oracle = JSON.parse(readFileSync(nodePath, "utf8"));
const retained = new Map();
for (const line of readFileSync(retainedPath, "utf8").split("\n")) {
    const index = line.indexOf(" ");
    if (index < 0) continue;
    const topic = line.slice(0, index);
    const payload = line.slice(index + 1);
    if (topic.startsWith("homeassistant/") && topic.endsWith("/config")) {
        try { retained.set(topic, JSON.parse(payload)); } catch {}
    }
}
const ignoredExtra = new Set(["linkquality", "last_seen"]);
const fields = [
    "name",
    "value_template",
    "payload_on",
    "payload_off",
    "device_class",
    "entity_category",
    "options",
];
function baseTopic(device) {
    return `zigbee2mqtt/${device.friendly_name ?? device.ieee}`;
}
function expectedCommand(device, payload) {
    if (payload.command_topic !== true) return payload.command_topic ?? null;
    const prefix = payload.command_topic_prefix ? `${payload.command_topic_prefix}/` : "";
    const postfix = payload.command_topic_postfix ? `/${payload.command_topic_postfix}` : "";
    return `${baseTopic(device)}/${prefix}set${postfix}`;
}
function expectedState(device, payload) {
    if (payload.state_topic === false) return null;
    if (payload.state_topic_postfix) return `${baseTopic(device)}/${payload.state_topic_postfix}`;
    return baseTopic(device);
}
const report = {format: "z2m-homeassistant-diff/1", compared: 0, missing: [], extra: [], mismatches: []};
for (const [ieee, device] of Object.entries(oracle.devices)) {
    const expectedTopics = new Set();
    for (const config of device.configs) {
        const topic = `homeassistant/${config.type}/${ieee}/${config.object_id}/config`;
        expectedTopics.add(topic);
        const actual = retained.get(topic);
        if (!actual) {
            report.missing.push({ieee, type: config.type, object_id: config.object_id});
            continue;
        }
        report.compared += 1;
        for (const field of fields) {
            const left = config.discovery_payload[field];
            const right = actual[field];
            if (JSON.stringify(left) !== JSON.stringify(right)) {
                report.mismatches.push({
                    ieee, type: config.type, object_id: config.object_id, field,
                    node: left === undefined ? null : left,
                    rust: right === undefined ? null : right,
                });
            }
        }
        const command = expectedCommand(device, config.discovery_payload);
        if (command && JSON.stringify(command) !== JSON.stringify(actual.command_topic)) {
            report.mismatches.push({ieee, type: config.type, object_id: config.object_id, field: "command_topic", node: command, rust: actual.command_topic ?? null});
        }
        const state = expectedState(device, config.discovery_payload);
        const actualState = actual.state_topic === undefined ? null : actual.state_topic;
        if (JSON.stringify(state) !== JSON.stringify(actualState)) {
            report.mismatches.push({ieee, type: config.type, object_id: config.object_id, field: "state_topic", node: state, rust: actualState});
        }
    }
    for (const topic of retained.keys()) {
        if (!topic.includes(`/${ieee}/`) || expectedTopics.has(topic)) continue;
        const object_id = topic.split("/")[3] ?? "";
        const config = retained.get(topic);
        const item = {ieee, topic, object_id, name: config?.name ?? null};
        if (ignoredExtra.has(object_id)) report.extra.push({...item, ignored: true});
        else report.extra.push({...item, ignored: false});
    }
}
report.verdict = report.missing.length === 0 && report.mismatches.length === 0 &&
    report.extra.every((entry) => entry.ignored) ? "MATCH" : "DIFF";
console.log(JSON.stringify(report, null, 2));
process.exitCode = report.verdict === "MATCH" ? 0 : 1;
