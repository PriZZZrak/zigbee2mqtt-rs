// Generate the committed OTA differential fixtures from the pinned upstream
// zigbee-herdsman v11.2.0 implementation.
//
// Usage: tsx tools/oracle/generate-ota.mjs
//
// Node is not required by `cargo test`; the Rust gate reads the committed JSON.

import {readFileSync, writeFileSync} from "node:fs";
import path from "node:path";
import {fileURLToPath} from "node:url";
import {handle} from "./packages/ota.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const data = path.join(root, ".upstream/zigbee-herdsman/test/data");
const output = path.join(
    root,
    "crates/zigbee-apiarist/tests/fixtures/ota.json",
);

const fixtures = [
    "zbminir2_v1.0.8.ota",
    "manuf-tags-tradfri-cv-cct-unified_release_prod_v587757105_33e34452-9267-4665-bc5a-844c8f61f063.ota",
    "padded-tretakt_smart_plug_soc-0x1100-2.4.25-prod.ota.ota.signed",
    "telink-aes-A60_RGBW_T-0x00B6-0x03483712-MF_DIS.OTA",
];

const parsed = [];
for (const name of fixtures) {
    const file = path.join(data, name);
    const result = await handle({op: "parse", file});
    parsed.push({name, ...result});
}

const main = parsed.find((entry) => entry.name === "zbminir2_v1.0.8.ota");
const total = main.header.totalImageSize;
const file = path.join(data, main.name);

const blockCases = [
    {name: "default-offset-0", fileOffset: 0, maximumDataSize: 50},
    {name: "default-offset-50", fileOffset: 50, maximumDataSize: 50},
    {name: "short-tail", fileOffset: total - 10, maximumDataSize: 50},
    {name: "insta-40", manufacturerCode: 0x117a, fileOffset: 0, maximumDataSize: 64},
    {name: "dresden-40", manufacturerCode: 0x1135, fileOffset: 0, maximumDataSize: 64},
    {
        name: "legrand-reset-hack",
        manufacturerCode: 0x1021,
        fileOffset: 50,
        maximumDataSize: 12,
    },
    {
        name: "legrand-max-size",
        manufacturerCode: 0x1021,
        fileOffset: 0,
        maximumDataSize: 64,
    },
    {name: "bosch-default", manufacturerCode: 0x1209, fileOffset: 0, maximumDataSize: 50},
    {name: "coolkit-default", manufacturerCode: 0x1286, fileOffset: 0, maximumDataSize: 50},
    {name: "max-12", fileOffset: 0, maximumDataSize: 12},
    {name: "max-0", fileOffset: 0, maximumDataSize: 0},
    {name: "base-40", fileOffset: 0, maximumDataSize: 100, baseSize: 40},
    {name: "page-120", fileOffset: 0, maximumDataSize: 50, pageSize: 120},
    {name: "page-30", fileOffset: 0, maximumDataSize: 50, pageSize: 30},
];

const blocks = [];
for (const blockCase of blockCases) {
    const result = await handle({op: "block", file, ...blockCase});
    blocks.push({...blockCase, responses: result.responses});
}

const baseIndex = [
    {
        manufacturerCode: 4742,
        imageType: 8,
        fileVersion: 10,
        url: "https://example.invalid/base.ota",
        modelId: "TEST",
        manufacturerName: ["Test"],
        releaseNotes: "base",
    },
];

const matchingCases = [
    {
        name: "upgrade-available",
        index: baseIndex,
        current: {manufacturerCode: 4742, imageType: 8, fileVersion: 1, hardwareVersion: 1},
        modelID: "TEST",
        manufacturerName: "Test",
    },
    {
        name: "same-version-not-available",
        index: baseIndex,
        current: {manufacturerCode: 4742, imageType: 8, fileVersion: 10, hardwareVersion: 1},
        modelID: "TEST",
        manufacturerName: "Test",
    },
    {
        name: "downgrade",
        index: baseIndex,
        current: {manufacturerCode: 4742, imageType: 8, fileVersion: 12, hardwareVersion: 1},
        modelID: "TEST",
        manufacturerName: "Test",
        downgrade: true,
    },
    {
        name: "model-mismatch",
        index: [{...baseIndex[0], modelId: "OTHER"}],
        current: {manufacturerCode: 4742, imageType: 8, fileVersion: 1, hardwareVersion: 1},
        modelID: "TEST",
        manufacturerName: "Test",
    },
    {
        name: "manufacturer-mismatch",
        index: [{...baseIndex[0], manufacturerName: ["Other"]}],
        current: {manufacturerCode: 4742, imageType: 8, fileVersion: 1, hardwareVersion: 1},
        modelID: "TEST",
        manufacturerName: "Test",
    },
    {
        name: "extra-model-override",
        index: [{...baseIndex[0], modelId: "EXTRA"}],
        current: {manufacturerCode: 4742, imageType: 8, fileVersion: 1, hardwareVersion: 1},
        modelID: "TEST",
        manufacturerName: "Test",
        extraMetas: {modelId: "EXTRA"},
    },
    {
        name: "extra-manufacturer-override",
        index: [{...baseIndex[0], manufacturerName: ["Extra"]}],
        current: {manufacturerCode: 4742, imageType: 8, fileVersion: 1, hardwareVersion: 1},
        modelID: "TEST",
        manufacturerName: "Test",
        extraMetas: {manufacturerName: "Extra"},
    },
    {
        name: "hardware-min-extra",
        index: [{...baseIndex[0], hardwareVersionMin: 2}],
        current: {manufacturerCode: 4742, imageType: 8, fileVersion: 1, hardwareVersion: 1},
        modelID: "TEST",
        manufacturerName: "Test",
        extraMetas: {hardwareVersionMin: 2},
    },
    {
        name: "hardware-min-reject",
        index: [{...baseIndex[0], hardwareVersionMin: 2}],
        current: {manufacturerCode: 4742, imageType: 8, fileVersion: 1, hardwareVersion: 1},
        modelID: "TEST",
        manufacturerName: "Test",
    },
    {
        name: "header-string-mismatch",
        index: [{...baseIndex[0], otaHeaderString: "other"}],
        current: {manufacturerCode: 4742, imageType: 8, fileVersion: 1, hardwareVersion: 1},
        modelID: "TEST",
        manufacturerName: "Test",
        extraMetas: {otaHeaderString: "expected"},
    },
    {
        name: "file-version-window",
        index: [{...baseIndex[0], minFileVersion: 2, maxFileVersion: 5}],
        current: {manufacturerCode: 4742, imageType: 8, fileVersion: 4, hardwareVersion: 1},
        modelID: "TEST",
        manufacturerName: "Test",
    },
    {
        name: "file-version-window-reject",
        index: [{...baseIndex[0], minFileVersion: 2, maxFileVersion: 5}],
        current: {manufacturerCode: 4742, imageType: 8, fileVersion: 6, hardwareVersion: 1},
        modelID: "TEST",
        manufacturerName: "Test",
    },
    {
        name: "force-equal-version",
        index: [{...baseIndex[0], force: true}],
        current: {manufacturerCode: 4742, imageType: 8, fileVersion: 10, hardwareVersion: 1},
        modelID: "TEST",
        manufacturerName: "Test",
    },
];

const matching = [];
for (const matchingCase of matchingCases) {
    const result = await handle({op: "matching", ...matchingCase});
    matching.push({...matchingCase, expected: result});
}

const fixture = {
    revision: "zigbee-herdsman 11.2.0 (c1a54e3d)",
    generatedBy: "tools/oracle/generate-ota.mjs",
    fixtures: parsed,
    blocks,
    matching,
};

writeFileSync(output, `${JSON.stringify(fixture, null, 2)}\n`);
console.log(`wrote ${path.relative(root, output)}`);
