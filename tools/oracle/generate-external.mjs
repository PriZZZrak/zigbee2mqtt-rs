// Generate external-definition precedence fixtures from pinned
// zigbee-herdsman-converters 26.125.0 (zigbee2mqtt 2.14.3).
import {writeFileSync} from "node:fs";
import path from "node:path";
import {fileURLToPath} from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const converters = path.join(
    root,
    ".upstream/zigbee2mqtt/node_modules/.pnpm/zigbee-herdsman-converters@26.125.0_supports-color@7.2.0/node_modules/zigbee-herdsman-converters/dist/index.js",
);
const {addExternalDefinition, removeExternalDefinitions, findByDevice} = await import(converters);

const definition = (model, vendor, priority) => ({
    model,
    vendor,
    description: vendor,
    zigbeeModel: [model],
    fromZigbee: [],
    toZigbee: [],
    exposes: [],
    ...(priority === undefined
        ? {}
        : {fingerprint: [{modelID: model, manufacturerName: "M", priority}]}),
});
const device = (model) => ({
    type: "Router",
    modelID: model,
    manufacturerName: "M",
    ieeeAddr: "0x00124b0000000001",
    endpoints: [],
});
const cases = [];
async function run(name, first, second, model = "DUP") {
    removeExternalDefinitions();
    addExternalDefinition(first);
    addExternalDefinition(second);
    const selected = await findByDevice(device(model), false);
    cases.push({
        name,
        first: {model: first.model, vendor: first.vendor},
        second: {model: second.model, vendor: second.vendor},
        expected: selected ? {model: selected.model, vendor: selected.vendor} : null,
    });
}
await run("last-added-wins", definition("DUP", "A"), definition("DUP", "B"));
await run("higher-fingerprint-wins", definition("DUP", "A", 5), definition("DUP", "B", 10));
await run("equal-priority-last-added-wins", definition("DUP", "A", 10), definition("DUP", "B", 10));
await run("different-model", definition("DUP", "A"), definition("OTHER", "B"));

writeFileSync(
    path.join(root, "crates/z2m-rs/tests/fixtures/external_precedence.json"),
    `${JSON.stringify({revision: "zigbee-herdsman-converters 26.125.0", cases}, null, 2)}\n`,
);
console.log("wrote external_precedence.json");
