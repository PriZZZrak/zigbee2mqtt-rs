// Upstream HomeAssistant discovery oracle.
//
// Runs the pinned zigbee2mqtt HomeAssistant extension's `discover()` against
// real converter definitions or a raw expose fixture and writes the final
// discovery payloads (the same shape that is published to MQTT).
//
// It does not load the Zigbee2MQTT controller, open MQTT, a coordinator or a
// serial port. `mqtt.publish` is replaced with an in-memory capture.
//
// Usage:
//   tsx --tsconfig .upstream/zigbee2mqtt/tsconfig.json \
//     tools/virtual-node/homeassistant-oracle.mjs \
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
const fromRoot = (value) => resolve(root, value);
const fixturePath = fromRoot(arg("--fixture", "tools/virtual-node/fixtures/homeassistant-multi-endpoint.json"));
const packageRoot = fromRoot(arg("--package", ".upstream/zigbee2mqtt/node_modules/zigbee-herdsman-converters"));
const externalPath = fromRoot(arg("--external", "tools/bench/fixtures/external/L101Ze_z2m.js"));
const outPath = fromRoot(arg("--out", "target/homeassistant-oracle.json"));
// Rust emits the package version; pin the oracle to the same value so the
// common `origin`/`device` payloads are comparable.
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
const output = {format: "z2m-homeassistant-oracle/2", fixture: fixturePath, devices: {}};

function normalizeExpose(expose) {
    // Upstream constructors (`new Numeric(name, ...)` etc.) default the
    // label and binary value_on/value_off. Raw JSON fixtures bypass the
    // constructors, so apply the same defaults before calling the extension.
    if (expose.name !== undefined && expose.label === undefined) expose.label = expose.name;
    if (expose.type === "binary" || expose.type === "switch") {
        if (expose.value_on === undefined) expose.value_on = true;
        if (expose.value_off === undefined) expose.value_off = false;
    }
    for (const feature of expose.features ?? []) normalizeExpose(feature);
    return expose;
}

function makeDefinition(entry) {
    if (entry.exposes) {
        for (const expose of entry.exposes) normalizeExpose(expose);
        return {
            model: entry.model ?? "TEST",
            vendor: entry.vendor ?? "Acme",
            description: entry.description ?? "Test device",
            exposes: entry.exposes,
            meta: {},
        };
    }
    return upstream.prepare(entry.definition).definition;
}

for (const entry of fixture.devices) {
    const definition = makeDefinition(entry);
    const exposes = typeof definition.exposes === "function" ? definition.exposes({isDummyDevice: true}, {}) : definition.exposes;
    const published = [];
    const mqtt = {
        publish: async (topic, payload) => {
            published.push({topic, payload: JSON.parse(payload)});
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
    extension.zigbee2MQTTVersion = version;
    extension.discoveryTopic = "homeassistant";
    extension.discoveryRegex = new RegExp(`^${extension.discoveryTopic}/(.+?)/(.+?)/(.+)/config$`);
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
    await extension.discover(entity);

    output.devices[entry.ieee] = {
        model: definition.model,
        vendor: definition.vendor,
        description: definition.description,
        friendly_name: entry.friendly_name ?? entry.ieee,
        exposes,
        configs: published,
    };
}
writeFileSync(outPath, `${JSON.stringify(output, null, 2)}\n`);
console.log(outPath);
