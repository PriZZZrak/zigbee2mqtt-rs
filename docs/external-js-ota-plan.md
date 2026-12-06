# External JS and OTA port plan

Status: **proposal, 2026-12-06. Nothing in this document is implemented yet.**
This plan covers the two remaining upstream surfaces that are currently
explicit exclusions: external JavaScript beyond the single converter module,
and firmware OTA.

The short answer to the design question: **external converters are "JS plus
host functions"; external extensions are not.** Converters are declaration
objects (`fromZigbee`, `toZigbee`, `configure`, `onEvent`, `extend`, `ota`,
`exposes`) that call the converter host API we already provide. External
extensions are classes that receive the whole bridge object graph
(`zigbee`, `mqtt`, `state`, `publishEntityState`, `eventBus`, settings,
logger) and may import arbitrary Node modules. OTA is not an external-JS
feature at all: it is a Rust core subsystem plus a small `ota` metadata object
inside a converter definition.

## 1. Current state (evidence)

| Surface | Current behavior | Gap |
|---|---|---|
| External converter | One trusted `.js`/`.cjs`/`.mjs` file from `<data>/external_converters`, loaded at startup, external definitions take precedence. Lytko runs this way. | Multiple files, save/remove over MQTT, hot reload, `.invalid` quarantine, ESM transform, arbitrary npm imports |
| `bridge/converters` | Retained `{name, code}` list published at startup (`bridge.rs::publish_external_js`, `externalJS.ts:224-229`) | Not refreshed after save/remove; no edit path |
| External converters MQTT API | Not wired. Request dispatcher has no `converter/save`, `converter/remove` | Full upstream API |
| External extension | Explicitly unsupported; no `external_extensions` loader | Constructor/start/stop lifecycle and bridge objects |
| OTA | Not implemented. `definition.ota`, `otaExtraMetas()`, HA update entity, `genOta` catalog, `Endpoint::command_response`, adapter `wait_for` and OTA settings already exist | Everything below |
| OTA MQTT API | Not wired (`device/ota_update/check|update|schedule|unschedule`, downgrade/abort) | Full upstream API |
| OTA state | No `update` state transitions besides the HA update entity payload shape | Progress/remaining/installed/latest/source/release notes |

Relevant upstream sources:

- `lib/extension/externalJS.ts`, `externalConverters.ts`, `externalExtensions.ts`;
- `lib/extension/otaUpdate.ts`;
- `zigbee-herdsman/src/controller/helpers/ota.ts`;
- `zigbee-herdsman/src/controller/model/device.ts:1495-1899`;
- upstream tests: `test/extensions/externalConverters.test.ts` (14 cases),
  `externalExtensions.test.ts` (13), `otaUpdate.test.ts` (32), and
  `zigbee-herdsman/test/device-ota.test.ts` (79); OTA image fixtures under
  `zigbee-herdsman/test/data/`.

## 2. Upstream behavior to preserve

### 2.1 External converters

`ExternalConverters` extends `ExternalJSExtension`:

- scans `<data>/external_converters` for `.js`, `.cjs`, `.mjs`, skips
  `.tmp-ed42d4f2-*`, loads every valid file (not one);
- invalid files are renamed `*.invalid` and logged, so a broken file cannot
  retry on every start;
- `bridge/request/converter/save` validates `{name, code}`, writes the file,
  imports it, adds definitions, re-resolves device definitions and republishes
  `bridge/converters`;
- `bridge/request/converter/remove` removes the file and the definitions,
  re-resolves definitions, republishes;
- edits are hot: no process restart;
- `bridge/converters` is a retained array of `{name, code}`;
- modules may import `zigbee-herdsman-converters` libraries, `zigbee-herdsman`
  and Node builtins; upstream symlinks `node_modules` next to the data folder.

Our converter host already covers the definition/host surface used by the
pinned catalog (41/41 methods, 25/25 properties, nine differential cases,
36/36 golden scenarios). The remaining work is file/module management, not a
new converter API.

### 2.2 External extensions

`ExternalExtensions` loads classes such as:

```js
class Example {
  constructor(zigbee, mqtt, state, publishEntityState, eventBus,
              enableDisable, restart, addExtension, settings, logger) {
    this.mqtt = mqtt;
  }
  start() { this.mqtt.publish("example/extension", "start"); }
  stop()  { this.mqtt.publish("example/extension", "stop"); }
}
module.exports = Example;
```

Upstream also supports ESM default exports, multiple files, save/remove,
`.invalid` quarantine and lifecycle start/stop. Real extensions can read/modify
Zigbee entities, subscribe to the event bus and import arbitrary npm packages.
This is **not** just host functions: reproducing it requires a JS bridge object
model and a much wider trust boundary than the converter realm.

### 2.3 OTA

Upstream OTA is split between the Z2M extension and herdsman:

1. **Image/index layer** (`controller/helpers/ota.ts`):
   - index from `https://raw.githubusercontent.com/Koenkk/zigbee-OTA/master/index.json`
     (or `index1.json` for downgrade), or a local/override index;
   - firmware from URL or local file, SHA-512 check, parse Zigbee OTA header
     and sub-elements, manufacturer-specific quirks (Insta/Dresden/Legrand/
     Bosch/CoolKit), image matching by manufacturer/image type/version,
     model/manufacturer/hardware/otaHeaderString and `force`;
   - block/page payload construction with `default_maximum_data_size`.
2. **Device state machine** (`device.ts`):
   - `checkOta`, `updateOta`, `scheduleOta`, `unscheduleOta`, `abortOta`,
     `findMatchingOtaImage`;
   - `imageNotify` → wait for `queryNextImageRequest` → `queryNextImageResponse`;
   - wait for `imageBlockRequest`/`imagePageRequest` → `imageBlockResponse`
     streamed from the image with response delay;
   - wait for `upgradeEndRequest` → `upgradeEndResponse` or default response,
     wait for `deviceAnnounce` (120 s) and return the new version;
   - per-device in-progress/scheduled state, abort controller, request
     timeouts up to one hour for special manufacturers.
3. **Bridge extension** (`otaUpdate.ts`):
   - MQTT requests `device/ota_update/{check,update,schedule,unschedule}`
     (+`/downgrade`, `/abort`), URL/hex/file-name payloads;
   - writes hex firmware to `<data>/ota/`;
   - `update` state/progress/remaining/versions/source/release notes, HA
     update entity, automatic check on device `queryNextImageRequest`;
   - re-interview and re-configure after a successful update.

The upstream test corpus is substantial: 79 device OTA cases, 32 extension
cases and four image fixtures including a padded/signed image and Telink AES.

## 3. Feasibility constraints

- Pure Rust, no C/C++/assembly crypto. SHA-512 can use a pure-Rust RustCrypto
  crate (same policy as the existing rustls-rustcrypto TLS provider).
- HTTPS must reuse the bounded pure-Rust fetcher used by converter artifacts;
  no Node, no shell tools.
- OTA runs on the bridge event loop only as async waits; image parsing and
  hashing may use a bounded blocking worker. Reports, MQTT and the converter
  worker must continue while blocks stream.
- No arbitrary JS filesystem/network/process access. The external-JS trust
  boundary stays: pinned packages, builtins and the converter host API only.
- OTA firmware is third-party content: download at runtime into the data
  directory, never commit images, cap size and retention, validate SHA-512.
- No OTA on the coordinator, no NV/PAN/channel/key changes, no automatic
  downgrade, one OTA per device and a bounded global concurrency.
- Live OTA acceptance needs dedicated hardware and an authorized window; it
  must not be tested on the production network.

## 4. External converter plan (P0 for this plan)

### E1 — Multiple modules and deterministic ordering

- Replace `LazyStartupConfig.external_path: Option<PathBuf>` with a list;
  keep one-path compatibility.
- Collect every `.js`/`.cjs`/`.mjs`, skip `.tmp-ed42d4f2-*` and `*.invalid`,
  sort by filename; record the source name on each prepared definition.
- Extend the runtime `findDefinition` to search external modules in order and
  keep per-module definition caches. First match wins; document and test the
  order against upstream.
- Remove the `multiple external converters are not supported` startup error.
- Tests: 0/1/2/many modules, duplicate model/zigbeeModel, broken module
  isolated, precedence over package definitions.

### E2 — CJS/ESM module loading and import policy

- Verify current `.mjs` behavior. The executor uses a CommonJS
  `new Function(exports, require, module, __filename, __dirname, source)`
  wrapper; ESM `import`/`export default` is not transformed. Add an ESM-to-CJS
  transform for the subset used by converter files (default export, named
  exports) or reject `.mjs` explicitly until implemented.
- Add import resolution tests for the upstream assets:
  `mock-external-converter.mjs` (`node:path`, converter `lib/modernExtend`)
  and the CJS counterpart.
- Import policy: allow the host builtins, `zigbee-herdsman`,
  `zigbee-herdsman-converters` self-imports and relative files under the data
  directory. Reject other npm packages with an explicit error; do not
  implement the upstream `node_modules` symlink.
- Bound module size, parse/eval time and definition count.

### E3 — Save/remove MQTT API and hot reload

- Add `converter/save` and `converter/remove` to the bridge request dispatch.
- Validate `{name, code}`: extension whitelist, no path separators, code size
  limit, atomic write to a temp file then rename.
- Load the new module before replacing the old definitions; on syntax/load
  error keep the previous definitions and rename the bad file `.invalid`.
- Re-resolve all device definitions (the equivalent of upstream
  `resolveDevicesDefinitions(true)`) and dispatch `devices_changed`/exposes
  updates without a restart. Do not re-interview devices merely because an
  external converter changed.
- Publish `bridge/converters` as retained `{name, code}` after every
  successful save/remove; also expose `bridge/response/converter/save|remove`.
- Remove corresponding definitions on delete; keep package definitions
  untouched.
- Tests: edit/reload, save invalid code, remove unknown file, remove active
  definition, two modules with the same model, restart persistence.

### E4 — Invalid/quarantine and rollback

- Rename invalid files to `<name>.invalid` and do not retry them; log path and
  error.
- Keep the last valid in-memory definitions if a save fails.
- Ensure `enable_external_js: false` disables loading, save and remove.
- Add a trust warning to the startup log and documentation.

### E5 — Acceptance

- Port the 14 upstream `externalConverters.test.ts` cases to Rust/runtime
  tests (CJS/ESM load, edit, multi-file, save/remove, invalid payload/code,
  disabled).
- Node/Rust differential: same external file loaded by both engines yields
  the same definition list, host calls and published `bridge/converters`.
- Lytko remains working; two external modules load deterministically.
- No arbitrary filesystem/network/process access in the external realm.

## 5. External extensions — decision required

Recommended: **keep external extensions explicitly unsupported in the first
release, and document the reason.** The upstream contract exposes mutable
bridge objects and arbitrary imports; matching it would either require a large
JS object model or weaken the security boundary the project deliberately keeps.

If the operator requires extensions, the only realistic option is a **v2
restricted extension API**, not upstream compatibility:

- constructor receives only a documented subset: `mqtt.publish` (bounded),
  `logger`, read-only settings snapshot, a filtered event subscription and a
  read-only device/state summary;
- no `zigbee` mutation, no `publishEntityState` bypass, no arbitrary npm
  imports, no fs/network/process;
- class `start`/`stop` with one bounded QuickJS realm per extension or a
  shared restricted realm; timeout and memory limits;
- clear errors for extensions that use unsupported objects;
- tests with the two upstream example classes (mqtt-only), plus negative tests
  for `zigbee`/`state` access.

This option is 10–15 developer-days and still does not run arbitrary upstream
extensions. It should be a separate decision after external converters and
OTA.

## 6. OTA plan (P1)

### O1 — Image and index layer (pure Rust)

- New module `crates/zigbee-apiarist/src/controller/helpers/ota.rs` (or
  `z2m-rs` equivalent) with `set_ota_configuration`, `parse_ota_header`,
  `parse_ota_image`, `parse_ota_sub_element`, image matching.
- Index fetch: `ota.zigbee_ota_override_index_location` (URL or local path),
  default zigbee-OTA latest/previous index, main+override merge semantics.
- Firmware fetch: HTTPS or local file under `<data>/ota`, SHA-512 validation,
  size caps, no path traversal, no arbitrary scheme.
- Port the upstream parser tests and use the four `.ota` fixtures; add a
  Node/Rust differential for header/element/matching output.
- Acceptance: identical parse/match results to upstream for all fixtures.

### O2 — ZCL/device transport

- Verify every `genOta` command encoding/decoding used by the flow
  (`queryNextImageRequest/Response`, `imageNotify`, `imageBlockRequest/
  Response`, `imagePageRequest`, `upgradeEndRequest/Response`, `defaultRsp`).
- Use the existing adapter `wait_for` and `Endpoint::command_response`; add
  per-endpoint OTA waiter registration/cancellation with timeouts.
- Verify `queryNextImageRequest` reaches the extension as a device message
  (`commandQueryNextImageRequest`) and preserve the transaction sequence
  number for the response.
- Build a fake ZNP OTA device test: query → image notify → block/page stream →
  upgrade end → announce, including chunk boundaries and timeouts.

### O3 — Device OTA state machine

- Implement the herdsman device surface: `find_matching_ota_image`,
  `check_ota`, `update_ota`, `schedule_ota`, `unschedule_ota`, `abort_ota`,
  `ota_extra_metas` use, per-device `scheduledOta`/`otaInProgress`.
- Notify flow, block/page streaming with `image_block_response_delay`,
  manufacturer quirks (Insta/Dresden/Legrand/Bosch/CoolKit), progress and
  remaining calculation, abort with `ABORT` block response.
- `upgradeEndResponse` (or default response on failure), wait for
  `deviceAnnounce` up to 120 s, re-interview/re-configure after success.
- One OTA per device, bounded global concurrency, explicit errors for missing
  endpoint/OTA support/already in progress, no coordinator OTA.
- Tests: port the 79 `device-ota.test.ts` cases (or map each one); fake ZNP
  timing tests; abort/timeout/retry.

### O4 — Bridge extension and MQTT/HA API

- New `extensions/ota_update.rs`:
  - request topics `device/ota_update/{check,update,schedule,unschedule}`,
    `.../downgrade`, `.../abort`; URL, hex/file-name and data-setting payloads;
  - hex firmware written under `<data>/ota/`, cleanup on unschedule;
  - response topics and error strings (`Invalid payload`, device not found,
    no OTA support, already in progress, no image, etc.);
  - `update` state/progress/remaining/installed/latest/source/release notes
    and automatic check on device request (interval, disable flags);
  - re-interview/re-configure after success.
- HA update entity already exists; align its state/command mapping with the
  new state payload.
- Tests: port the 32 `otaUpdate.test.ts` cases; retained state and response
  topics; restart cleanup of `updating` state.

### O5 — Operations and safety

- Configuration: honor existing `ota.*` defaults; add an initial feature gate
  (`advanced.enable_ota` or equivalent) default off until HIL passes, then
  align with upstream behavior.
- Firmware storage: `<data>/ota`, max file size, retention/cleanup, never in
  git; no firmware redistribution.
- Network: HTTPS only for remote URLs, explicit allowlist/override, timeout
  and body caps; offline mode must not fetch.
- Concurrency: one active OTA per device, a bounded global queue; do not block
  reports/MQTT/converter worker; log progress and failures.
- No NV/PAN/channel/key changes; no automatic downgrade; abort must send the
  ABORT block response.
- Metrics: OTA state, bytes, progress, remaining, failures; no payload
  retention of firmware bytes in diagnostics.

### O6 — Tests, differential and HIL

- Unit/golden: parser, index merge, matching, SHA-512 failures, malformed
  images, manufacturer quirks.
- Fake ZNP: full block/page/upgrade-end flow, timeouts, abort, announce wait.
- Node/Rust differential: image parse and OTA extension request/response
  fixtures, with deterministic clock.
- Offline end-to-end with a fake OTA device and a local index.
- Authorized HIL on a **dedicated** OTA-capable device (not production):
  check, update, abort, resume, failure path; measure responsiveness/RSS and
  verify reports from other devices continue.
- Acceptance: no regression in reports; exact response/state payloads; no
  unverified "OTA works for all devices" claim.

## 7. Test and evidence matrix

| Area | Upstream evidence | Rust target |
|---|---|---|
| External converters | 14 extension cases + CJS/MJS assets | runtime/bridge tests + Node differential |
| External extensions | 13 cases + CJS/MJS assets | only if restricted API approved |
| OTA images/index | 4 image fixtures + helper tests | parser golden + Node differential |
| OTA device | 79 `device-ota` cases | ported suite + fake ZNP |
| OTA extension/API | 32 `otaUpdate` cases | ported suite + MQTT fixtures |
| OTA live | — | authorized dedicated-device HIL |

## 8. Security and non-goals

- External converters remain operator opt-in and trusted; no fs, network,
  process, arbitrary npm or arbitrary module loading.
- External extensions are not supported in the first release; a restricted
  API is a separate decision.
- No OTA firmware redistribution; no OTA on coordinator/production network
  without authorization; no downgrade by default.
- No C/C++/assembly crypto or native libraries; pure-Rust SHA-512 and HTTPS.
- No claims of full device-catalog, HA or Windfront parity from these
  surfaces; OTA is device/manufacturer-specific and required HIL remains
  pending.

## 9. Suggested order and effort

1. External converters E1–E5: **10–13 developer-days** (2–3 weeks).
2. OTA O1–O6: **33–38 developer-days** (7–8 weeks), including test porting;
   live HIL is a separate calendar window.
3. External extensions restricted API (optional): **10–15 developer-days**.

Recommended sequence: external converters first (small, immediate operator
value and removes the multiple-file limit), then OTA image/index + fake ZNP,
then the OTA state machine/API, then HIL. Do not start external extensions
until the converter and OTA work is stable.

## 10. Open decisions

- External extensions: explicit unsupported (recommended) vs restricted v2
  API; if v2, which objects are allowed?
- ESM: transform the converter subset vs reject `.mjs` until the transform is
  proven.
- OTA feature gate name/default and whether automatic checks are enabled
  before HIL.
- OTA image source policy: default zigbee-OTA index + local override; whether
  arbitrary operator URLs are allowed (upstream allows them).
- Which dedicated device/binary is available for HIL, and the authorized
  window.
