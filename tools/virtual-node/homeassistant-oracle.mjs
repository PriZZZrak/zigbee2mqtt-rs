// Upstream HomeAssistant discovery oracle.
//
// Runs the pinned zigbee2mqtt HomeAssistant extension's getConfigs() against
// real converter definitions and writes the pre-publish discovery entries.
// It does not start MQTT, a coordinator or a real Zigbee2MQTT instance.
//
// Usage:
//   tsx tools/virtual-node/homeassistant-oracle.mjs \
//     --fixture tools/virtual-node/fixtures/homeassistant-multi-endpoint.json \
//     --external tools/bench/fixtures/external/L101Ze_z2m.js --out node-ha.json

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
const fixturePath = resolve(arg("--fixture", join(here, "fixtures/homeassistant-multi-endpoint.json")));
const packageRoot = resolve(arg("--package", join(root, ".upstream/zigbee2mqtt/node_modules/zigbee-herdsman-converters")));
const externalPath = resolve(arg("--external", join(root, "tools/bench/fixtures/external/L101Ze_z2m.js")));
const outPath = resolve(arg("--out", join(root, "target/homeassistant-oracle.json")));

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
const output = {format: "z2m-homeassistant-oracle/1", fixture: fixturePath, devices: {}};

for (const entry of fixture.devices) {
    const prepared = upstream.prepare(entry.definition);
    const definition = prepared.definition;
    const exposes = typeof definition.exposes === "function" ? definition.exposes({isDummyDevice: true}, {}) : definition.exposes;
    const entity = {
        definition,
        isDevice: () => true,
        isGroup: () => false,
        options: {ID: entry.ieee},
        endpoint: (name) => (name ? {ID: 1, name} : undefined),
        exposes: () => exposes,
        zh: {endpoints: []},
        ieeeAddr: entry.ieee,
        name: entry.friendly_name ?? entry.ieee,
    };
    const extension = new HomeAssistant({}, {}, {}, async () => {}, {}, async () => {}, async () => {}, async () => {});
    output.devices[entry.ieee] = {
        model: definition.model,
        vendor: definition.vendor,
        friendly_name: entry.friendly_name ?? entry.ieee,
        configs: extension.getConfigs(entity),
    };
}
writeFileSync(outPath, `${JSON.stringify(output, null, 2)}\n`);
console.log(outPath);
