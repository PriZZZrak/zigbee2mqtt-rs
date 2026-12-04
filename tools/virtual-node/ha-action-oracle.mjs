// Upstream Home Assistant action-sequence oracle.
//
// Runs the pinned upstream `HomeAssistant` extension for one device:
//   1. `discover(entity)` (initial retained discovery),
//   2. `onPublishEntityState({message: {action: ...}})` for each action.
//
// It records every `mqtt.publish` call (topic, payload, retain, qos) without
// opening MQTT, a coordinator or a serial port. This is the sequence HA
// consumes when a button action arrives.
//
// Usage:
//   tsx --tsconfig .upstream/zigbee2mqtt/tsconfig.json \
//     tools/virtual-node/ha-action-oracle.mjs \
//     --definition tools/virtual-node/fixtures/ha-action-zt-beu1.json \
//     --out /tmp/ha-action.json

import {readFileSync, writeFileSync} from "node:fs";
import {dirname, join, resolve} from "node:path";
import {fileURLToPath} from "node:url";
import "./ha-env.mjs";
import {HomeAssistant} from "../../.upstream/zigbee2mqtt/lib/extension/homeassistant.ts";
import * as settings from "../../.upstream/zigbee2mqtt/lib/util/settings.ts";
import {createUpstream} from "../bench/upstream.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "..", "..");
function arg(name, fallback) {
    const index = process.argv.indexOf(name);
    return index >= 0 ? process.argv[index + 1] : fallback;
}
const fromRoot = (value) => resolve(root, value);
const fixturePath = fromRoot(arg("--definition", "tools/virtual-node/fixtures/ha-action-zt-beu1.json"));
const packageRoot = fromRoot(arg("--package", ".upstream/zigbee2mqtt/node_modules/zigbee-herdsman-converters"));
const externalPath = fromRoot(arg("--external", "tools/bench/fixtures/external/L101Ze_z2m.js"));
const outPath = fromRoot(arg("--out", "target/ha-action-oracle.json"));
const version = arg("--version", "0.1.0");
const coordinator = arg("--coordinator", "0x00124b0024c2d400");

settings.reRead();
settings.set(["homeassistant"], {
    enabled: true,
    discovery_topic: "homeassistant",
    status_topic: "homeassistant/status",
    legacy_action_sensor: false,
    experimental_event_entities: false,
});

const upstream = createUpstream({packageRoot, externalPath});
const fixture = JSON.parse(readFileSync(fixturePath, "utf8"));
const entry = fixture.device;
const definition = upstream.prepare(entry.definition).definition;
const exposes = typeof definition.exposes === "function" ? definition.exposes({isDummyDevice: true}, {}) : definition.exposes;

const published = [];
const mqtt = {
    publish: async (topic, payload, options = {}) => {
        const base = options.baseTopic ?? settings.get().mqtt.base_topic;
        const full = topic.startsWith(`${base}/`) || !base ? topic : `${base}/${topic}`;
        let parsed;
        try {
            parsed = JSON.parse(payload);
        } catch {
            parsed = payload;
        }
        published.push({
            topic: full,
            raw_topic: topic,
            base_topic: base,
            payload: parsed,
            retain: options.clientOptions?.retain ?? false,
            qos: options.clientOptions?.qos ?? 0,
        });
    },
    subscribe: async () => {},
    unsubscribe: async () => {},
};

const entity = {
    ID: entry.ieee,
    definition,
    isDevice: () => true,
    isGroup: () => false,
    interviewed: true,
    options: {ID: entry.ieee},
    endpoint: (name) => (name ? {ID: 1, name} : undefined),
    exposes: () => exposes,
    zh: {endpoints: [], softwareBuildID: entry.software_build_id ?? null, hardwareVersion: null},
    ieeeAddr: entry.ieee,
    name: entry.friendly_name ?? entry.ieee,
};

const extension = new HomeAssistant({}, {}, {}, async () => {}, {}, async () => {}, async () => {}, async () => {});
extension.mqtt = mqtt;
extension.zigbee = {resolveEntity: () => entity};
extension.zigbee2MQTTVersion = version;
extension.discoveryTopic = "homeassistant";
extension.discoveryRegex = new RegExp(`^${extension.discoveryTopic}/(.+?)/(.+?)/(.+)/config$`);
extension.discoveryRegexWoTopic = new RegExp(`^${extension.discoveryTopic}/(.+?)/(.+?)/(.+)$`);
extension.discoveryOrigin = {name: "Zigbee2MQTT", sw: version, url: "https://www.zigbee2mqtt.io"};
extension.bridge = {
    ID: "bridge",
    isDevice: () => false,
    isGroup: () => false,
    options: {ID: "bridge"},
    name: "Zigbee2MQTT Bridge",
    hardwareVersion: "",
    firmwareVersion: "",
};
extension.bridgeIdentifier = `zigbee2mqtt_bridge_${coordinator}`;

const steps = [];
async function record(step, fn) {
    const before = published.length;
    await fn();
    steps.push({step, publishes: published.slice(before)});
}

await record("discover", () => extension.discover(entity));
for (const action of fixture.actions ?? ["single"]) {
    await record(`action:${action}`, () => extension.onPublishEntityState({entity, message: {action}}));
}

const output = {
    format: "z2m-ha-action-oracle/1",
    fixture: fixturePath,
    device: {
        ieee: entry.ieee,
        friendly_name: entry.friendly_name ?? entry.ieee,
        model: definition.model,
        vendor: definition.vendor,
        description: definition.description,
        exposes,
    },
    steps,
};
writeFileSync(outPath, `${JSON.stringify(output, null, 2)}\n`);
console.log(outPath);
