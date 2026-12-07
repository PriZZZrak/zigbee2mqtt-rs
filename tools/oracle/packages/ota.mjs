// Oracle adapter for the pinned zigbee-herdsman OTA implementation.
// Upstream revision: zigbee-herdsman v11.2.0 (c1a54e3d).
//
// Surfaces:
//   parse    - parseOtaImage header/element/data parity
//   block    - real OtaSession imageBlockResponse payloads (manufacturer quirks)
//   matching - Device.prototype.checkOta matching/availability

import {mkdtempSync, writeFileSync, rmSync} from "node:fs";
import {createHash} from "node:crypto";
import {tmpdir} from "node:os";
import path from "node:path";

const HERDSMAN =
    "../../../.upstream/zigbee2mqtt/node_modules/.pnpm/zigbee-herdsman@11.2.0_supports-color@7.2.0/node_modules/zigbee-herdsman/dist";

async function otaModule() {
    return import(`${HERDSMAN}/controller/helpers/ota.js`);
}

async function deviceModule() {
    return import(`${HERDSMAN}/controller/model/device.js`);
}

async function readImage(job) {
    if (job.hex) {
        return Buffer.from(job.hex, "hex");
    }
    const {getOtaFirmware, setOtaConfiguration} = await otaModule();
    setOtaConfiguration(path.resolve("."), undefined);
    return getOtaFirmware(job.file, undefined);
}

function elementHash(element) {
    return createHash("sha256").update(Buffer.from(element.data)).digest("hex");
}

function zclFrame(commandId, tsn, payload) {
    return {
        header: {isGlobal: false, isSpecific: true, transactionSequenceNumber: tsn},
        command: {ID: commandId},
        payload,
    };
}

async function runSession(image, request, pageOffset, pageSize, baseSize) {
    const responses = [];
    let upgradeResolve;
    let upgradePromise;
    let blockSent = false;
    let pageSent = false;
    const usePage = pageSize > 0;

    const upgradeFrame = () =>
        zclFrame(6, 0x43, {
            status: 0,
            manufacturerCode: request.manufacturerCode,
            imageType: request.imageType,
            fileVersion: request.fileVersion,
        });

    const makeUpgrade = () => {
        upgradePromise = new Promise((resolve) => {
            upgradeResolve = resolve;
        });
    };

    const waitForOtaCommand = (_endpointId, commandId) => {
        if (commandId === 3 && !usePage && !blockSent) {
            blockSent = true;
            return {promise: Promise.resolve(zclFrame(3, 0x42, request)), cancel() {}};
        }
        if (commandId === 4 && usePage && !pageSent) {
            pageSent = true;
            return {
                promise: Promise.resolve(
                    zclFrame(4, 0x42, {
                        ...request,
                        pageSize,
                        responseSpacing: 0,
                    }),
                ),
                cancel() {},
            };
        }
        if (commandId === 6) {
            makeUpgrade();
            return {promise: upgradePromise, cancel() {}};
        }
        return {promise: new Promise(() => {}), cancel() {}};
    };

    const endpoint = {
        ID: 1,
        async commandResponse(_cluster, command, payload) {
            responses.push({command, payload});
            if (command === "imageBlockResponse" && upgradeResolve) {
                upgradeResolve(upgradeFrame());
                upgradeResolve = undefined;
            }
        },
    };

    const session = new (await otaModule()).OtaSession(
        "0x00124b0000000001",
        endpoint,
        image,
        () => {},
        {requestTimeout: 2000, responseDelay: 0, baseSize},
        waitForOtaCommand,
    );
    await session.run(new AbortController().signal);
    return responses.map(({command, payload}) => ({
        command,
        status: payload.status,
        manufacturerCode: payload.manufacturerCode,
        imageType: payload.imageType,
        fileVersion: payload.fileVersion,
        fileOffset: payload.fileOffset,
        dataSize: payload.dataSize,
        dataHex: payload.data ? Buffer.from(payload.data).toString("hex") : undefined,
    }));
}

export async function handle(job) {
    if (job.op === "parse") {
        const {parseOtaImage} = await otaModule();
        const image = parseOtaImage(await readImage(job));
        return {
            header: image.header,
            elements: image.elements.map((element) => ({
                tagId: element.tagId,
                length: element.length,
                dataSha256: elementHash(element),
            })),
            rawLength: image.raw.length,
        };
    }

    if (job.op === "block") {
        const {parseOtaImage} = await otaModule();
        const image = parseOtaImage(await readImage(job));
        const request = {
            manufacturerCode: job.manufacturerCode ?? image.header.manufacturerCode,
            imageType: job.imageType ?? image.header.imageType,
            fileVersion: job.fileVersion ?? image.header.fileVersion,
            fileOffset: job.fileOffset ?? 0,
            maximumDataSize: job.maximumDataSize ?? 50,
        };
        const responses = await runSession(
            image,
            request,
            job.pageOffset ?? 0,
            job.pageSize ?? 0,
            job.baseSize ?? 50,
        );
        return {responses};
    }

    if (job.op === "matching") {
        const {Device} = await deviceModule();
        const directory = mkdtempSync(path.join(tmpdir(), "z2m-ota-match-"));
        const index = path.join(directory, "index.json");
        writeFileSync(index, JSON.stringify(job.index));
        try {
            const fake = {
                modelID: job.modelID,
                manufacturerName: job.manufacturerName,
                meta: job.meta ?? {},
                endpoints: [],
                ieeeAddr: "0x00124b0000000001",
            };
            fake.findMatchingOtaImage = Device.prototype.findMatchingOtaImage;
            const result = await Device.prototype.checkOta.call(
                fake,
                {url: index, downgrade: Boolean(job.downgrade)},
                job.current,
                job.extraMetas ?? {},
                {ID: 1},
            );
            return {
                available: result.available,
                current: result.current,
                availableMeta: result.availableMeta ?? null,
            };
        } finally {
            rmSync(directory, {recursive: true, force: true});
        }
    }

    throw new Error(`unknown ota op '${job.op}'`);
}
