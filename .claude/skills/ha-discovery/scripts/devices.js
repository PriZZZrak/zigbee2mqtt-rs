// Runs zigbee2mqtt's own Home Assistant extension (dist/extension/homeassistant.js of the
// zigbee2mqtt npm package, its other modules stubbed) on the devices written by
// `zigbee2mqtt-rs print-definition --discovery` and writes every message it publishes, by topic.
// Extra settings (e.g. legacy_action_sensor) can be merged in with Z2M_SETTINGS='<json>'.
//
// The definitions' `meta.overrideHaDiscoveryPayload` comes from zigbee-herdsman-converters, which
// must resolve from NODE_PATH (.claude/skills/migrate-converter/scripts/hc-setup.sh).
//
// Usage: node devices.js <homeassistant.js> <dump.json> <out.json>
const Module = require("module");
const fs = require("fs");
const path = require("path");
const [haPath, oursPath, outPath] = process.argv.slice(2);
const ours = JSON.parse(require("fs").readFileSync(oursPath, "utf8"));
const BASE = "zigbee2mqtt";
const COORDINATOR = "0x00124b0011223344";
const settings = {
    homeassistant: { enabled: true, discovery_topic: "homeassistant", status_topic: "homeassistant/status", legacy_action_sensor: false, experimental_event_entities: false },
    advanced: { output: "json", cache_state: true, last_seen: "ISO_8601" },
    mqtt: { base_topic: BASE },
    availability: { enabled: true },
    frontend: { package: "zigbee2mqtt-windfront" },
};
// merged into each section, so `{"homeassistant": {"legacy_action_sensor": true}}` keeps the topics
for (const [key, value] of Object.entries(JSON.parse(process.env.Z2M_SETTINGS || "{}"))) {
    const isObject = (v) => v && typeof v === "object" && !Array.isArray(v);
    settings[key] = isObject(value) && isObject(settings[key]) ? { ...settings[key], ...value } : value;
}
const utils = {
    getZigbee2MQTTVersion: async () => ({ version: "2.14.4" }),
    deviceNotCoordinator: () => true,
    seconds: (s) => s * 1000,
    capitalize: (s) => s[0].toUpperCase() + s.slice(1),
    arrayUnique: (a) => [...new Set(a)],
    flatten: (a) => [].concat(...a),
    isAvailabilityEnabledForEntity: (e, s) => (e.options.disabled ? false : e.options.availability != null ? !!e.options.availability : s.availability.enabled),
    getScenes: () => [],
    sleep: async () => {},
    objectIsEmpty: (o) => Object.keys(o).length === 0,
    removeNullPropertiesFromObject: (o) => { for (const k of Object.keys(o)) if (o[k] == null) delete o[k]; },
};
const named = {
    isNumericExpose: (e) => e?.type === "numeric",
    isEnumExpose: (e) => e?.type === "enum",
    isBinaryExpose: (e) => e?.type === "binary",
    assertBinaryExpose: () => {}, assertNumericExpose: () => {}, assertEnumExpose: () => {},
};
const stubs = {
    "../util/logger": { __esModule: true, default: { debug() {}, info() {}, warning() {}, error() {} } },
    "../util/settings": { get: () => settings, LOG_LEVELS: ["error", "warning", "info", "debug"] },
    // zigbee2mqtt publishes with its own stringify (keys sorted)
    "../util/stringify": require(require("path").join(haPath, "../../util/stringify.js")),
    "../util/utils": { __esModule: true, default: utils, ...named },
    "./extension": { __esModule: true, default: class { constructor(zigbee, mqtt, state, publishEntityState, eventBus) { Object.assign(this, { zigbee, mqtt, state, publishEntityState, eventBus }); } } },
    "bind-decorator": { __esModule: true, default: (t, k, d) => d },
};
const load = Module._load;
Module._load = function (request, ...rest) { return request in stubs ? stubs[request] : load.call(this, request, ...rest); };
const { HomeAssistant } = require(haPath);

// herdsman's definitions by model (a white label's model gives its definition), prepared as
// zigbee2mqtt gets them (the meta of their extends merged in)
const herdsman = (() => {
    let hc;
    try {
        hc = require("zigbee-herdsman-converters");
    } catch {
        console.error("zigbee-herdsman-converters doesn't resolve: export NODE_PATH from migrate-converter's hc-setup.sh");
        process.exit(2);
    }
    const dir = path.join(path.dirname(require.resolve("zigbee-herdsman-converters/package.json")), "dist/devices");
    const byModel = new Map();
    for (const file of fs.readdirSync(dir).filter((f) => f.endsWith(".js")).sort()) {
        for (const def of require(path.join(dir, file)).definitions ?? []) {
            for (const model of [def.model, ...(def.whiteLabel ?? []).map((w) => w.model)]) {
                if (!byModel.has(model)) byModel.set(model, def);
            }
        }
    }
    const prepared = new Map();
    return (model) => {
        if (!byModel.has(model)) return undefined;
        if (!prepared.has(model)) prepared.set(model, hc.prepareDefinition(byModel.get(model)));
        return prepared.get(model);
    };
})();
const meta = (model) => {
    const hook = herdsman(model)?.meta?.overrideHaDiscoveryPayload;
    return hook ? { overrideHaDiscoveryPayload: hook } : undefined;
};

const devices = ours.devices.map((d) => ({
    isDevice: () => true, isGroup: () => false,
    ID: d.ieee, ieeeAddr: d.ieee, name: d.friendly_name,
    options: { ID: d.ieee },
    definition: { model: d.model, vendor: d.vendor, description: d.description, ota: d.ota || undefined, meta: meta(d.model) },
    exposes: () => JSON.parse(JSON.stringify(d.exposes)),
    interviewed: true,
    zh: { softwareBuildID: d.sw_build_id ?? undefined, hardwareVersion: undefined, endpoints: [] },
    endpoint: () => undefined,
}));
const published = {};
const mqtt = {
    publish: async (topic, payload, opts = {}) => { published[`${opts.baseTopic ?? BASE}/${topic}`] = payload; },
    subscribe: async () => {}, unsubscribe: async () => {},
};
const zigbee = {
    getCoordinatorVersion: async () => ({ type: "zStack3x0", meta: { revision: "Z-Stack 3.x.0 20240710" } }),
    firstCoordinatorEndpoint: () => ({ deviceIeeeAddress: COORDINATOR }),
    devicesIterator: function* () { yield* devices; },
    groupsIterator: function* () {},
    devicesAndGroupsIterator: function* () { yield* devices; },
    resolveEntity: (id) => devices.find((d) => d.ID === id || d.name === id),
};
const eventBus = new Proxy({}, { get: () => () => {} });
(async () => {
    const ha = new HomeAssistant(zigbee, mqtt, {}, async () => {}, eventBus);
    await ha.start();
    await ha.discover(ha.bridge);
    for (const d of devices) await ha.discover(d);
    const out = {};
    for (const [t, p] of Object.entries(published)) out[t] = p ? JSON.parse(p) : p;
    require("fs").writeFileSync(outPath, JSON.stringify(out, null, 1));
    process.exit(0);
})();
