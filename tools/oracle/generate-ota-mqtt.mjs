// Generate MQTT/HA update payload fixtures from the pinned zigbee2mqtt
// 2.14.3 extension implementation.
//
// Usage: tsx tools/oracle/generate-ota-mqtt.mjs
//
// Node is not required by `cargo test`; the Rust gate reads the committed JSON.

import {mkdtempSync, writeFileSync, rmSync, mkdirSync} from "node:fs";
import {tmpdir} from "node:os";
import path from "node:path";
import {fileURLToPath} from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const directory = mkdtempSync(path.join(tmpdir(), "z2m-ota-mqtt-"));
writeFileSync(
    path.join(directory, "configuration.yaml"),
    `version: 5
mqtt:
  base_topic: zigbee2mqtt
  server: mqtt://localhost:1883
serial: {}
frontend:
  enabled: false
homeassistant:
  enabled: true
  discovery_topic: homeassistant
advanced:
  log_level: info
  channel: 11
  network_key: GENERATE
  pan_id: GENERATE
  ext_pan_id: GENERATE
  enable_external_js: false
`,
);
process.env.ZIGBEE2MQTT_DATA = directory;

const unwrap = (module) => module.default?.default ?? module.default;
const OTA = unwrap(
    await import(`${root}/.upstream/zigbee2mqtt/dist/extension/otaUpdate.js`),
);
const {HomeAssistant} = await import(`${root}/.upstream/zigbee2mqtt/dist/extension/homeassistant.js`);
const ZDevice = unwrap(await import(`${root}/.upstream/zigbee2mqtt/dist/model/device.js`));
const settings = await import(`${root}/.upstream/zigbee2mqtt/dist/util/settings.js`);
const logger = unwrap(await import(`${root}/.upstream/zigbee2mqtt/dist/util/logger.js`));
logger.init();

function makeDevice(overrides = {}) {
    const device = Object.create(ZDevice.prototype);
    device.zh = {
        ieeeAddr: "0x01",
        type: "Router",
        meta: {},
        endpoints: [],
        checkOta: async () => ({
            available: true,
            current: {fileVersion: 10},
            availableMeta: {fileVersion: 12, url: "https://x", releaseNotes: "notes"},
        }),
        updateOta: async () => [{fileVersion: 10}, {fileVersion: 12}],
        abortOta() {},
        scheduleOta() {},
        unscheduleOta() {},
        scheduledOta: undefined,
        save() {},
        ...overrides,
    };
    device.definition = {
        ota: true,
        exposes: [],
        model: "TEST",
        vendor: "Test",
        description: "test",
    };
    Object.defineProperty(device, "name", {value: "lamp"});
    Object.defineProperty(device, "interviewed", {value: true});
    device.isDevice = () => true;
    device.isGroup = () => false;
    return device;
}

async function runAction(action, overrides = {}, message = {id: "0x01"}) {
    const device = makeDevice(overrides);
    const out = {};
    const state = {
        get: () => ({
            update: {
                installed_version: 9,
                latest_version: 9,
                latest_source: null,
                latest_release_notes: null,
            },
        }),
    };
    const mqtt = {
        publish: async (topic, payload) => {
            out.response = {topic, payload: JSON.parse(payload)};
        },
    };
    const publishEntityState = async (_device, payload) => {
        out.state = payload;
    };
    const extension = new OTA(
        {resolveEntity: () => device},
        mqtt,
        state,
        publishEntityState,
        {},
        {},
        async () => {},
        async () => {},
    );
    await extension.onMQTTMessage({
        topic: `zigbee2mqtt/bridge/request/device/ota_update/${action}`,
        message: JSON.stringify(message),
    });
    return out;
}

const cases = {};
cases.check_available = await runAction("check");
cases.check_unavailable = await runAction("check", {
    checkOta: async () => ({
        available: false,
        current: {fileVersion: 12},
        availableMeta: {fileVersion: 12, url: "https://x"},
    }),
});
cases.update_success = await runAction("update");
cases.update_no_image = await runAction("update", {
    updateOta: async () => [{fileVersion: 10}, undefined],
});
cases.schedule_default = await runAction("schedule");
cases.schedule_url = await runAction("schedule", {}, {id: "0x01", url: "https://example.invalid/fw.ota"});
cases.unschedule = await runAction("unschedule");

{
    const device = makeDevice();
    const messages = [];
    const state = {get: () => ({})};
    const mqtt = {
        publish: async (topic, payload) => {
            messages.push({topic, payload: JSON.parse(payload)});
        },
    };
    const extension = new HomeAssistant(
        {resolveEntity: () => device},
        mqtt,
        state,
        async () => {},
        {},
        {},
        async () => {},
        async () => {},
    );
    await extension.discover(device, true);
    const update = messages.find((message) => message.topic.endsWith("/update/config"));
    cases.ha_update_discovery = update;
}

const output = path.join(root, "crates/z2m-rs/tests/fixtures/ota_payloads.json");
mkdirSync(path.dirname(output), {recursive: true});
writeFileSync(
    output,
    `${JSON.stringify(
        {
            revision: "zigbee2mqtt 2.14.3 (3c841fdf)",
            generatedBy: "tools/oracle/generate-ota-mqtt.mjs",
            cases,
        },
        null,
        2,
    )}\n`,
);
console.log(`wrote ${path.relative(root, output)}`);
rmSync(directory, {recursive: true, force: true});
process.exit(0);
