# External JS port plan

Status: **proposal, 2026-12-06. Not implemented.** OTA is tracked separately in
[the OTA port plan](ota-port-plan.md).

This plan covers the remaining external-JavaScript surfaces: external
converters (multiple files, save/remove, hot reload, CJS/ESM) and external
extensions. It does not cover OTA; converter `ota` metadata is consumed by the
OTA subsystem in the other plan.

## 1. Current state (evidence)

| Surface | Current behavior | Gap |
|---|---|---|
| External converter | One trusted `.js`/`.cjs`/`.mjs` from `<data>/external_converters`, loaded at startup; external definitions take precedence. Lytko runs this way. | Multiple files, save/remove over MQTT, hot reload, `.invalid` quarantine, real ESM support, import policy |
| `bridge/converters` | Retained `{name, code}` list published at startup (`bridge.rs::publish_external_js`, upstream `externalJS.ts:224-229`) | Not refreshed after edits/removals |
| Converter MQTT API | Not wired; no `converter/save` or `converter/remove` request handlers | Full upstream API and hot reload |
| External extension | Explicitly unsupported; `external_extensions` is not loaded | Class lifecycle and bridge object API |
| Converter host API | 41/41 methods, 25/25 properties, nine differential `MATCH` cases, 36/36 golden scenarios | No major converter-host gap expected |

Relevant upstream sources:

- `lib/extension/externalJS.ts`, `externalConverters.ts`,
  `externalExtensions.ts`;
- tests: `test/extensions/externalConverters.test.ts` (14 cases),
  `externalExtensions.test.ts` (13), and the CJS/MJS assets under
  `test/assets/external_converters/` and `external_extensions/`.

## 2. Is external JS "only host functions"?

- **External converters: essentially yes.** They are definition objects
  (`fromZigbee`, `toZigbee`, `configure`, `onEvent`, `extend`, `ota`,
  `exposes`) that call the converter host API and import the pinned converter
  libraries or Node builtins. The host API is already covered. The missing
  work is module/file lifecycle, not new Zigbee host operations.
- **External extensions: no.** Upstream constructs a JS class with the full
  bridge object graph:
  `constructor(zigbee, mqtt, state, publishEntityState, eventBus,
  enableDisableExtension, restart, addExtension, settings, logger)` and calls
  `start`/`stop`. Extensions may also import arbitrary npm packages. Full
  same-JS support would expose mutable bridge internals and a much wider trust
  boundary than the converter realm.

Example upstream extension (mqtt-only):

```js
class Example {
  constructor(_zigbee, mqtt) { this.mqtt = mqtt; }
  start() { this.mqtt.publish("example/extension", "start"); }
  stop()  { this.mqtt.publish("example/extension", "stop"); }
}
module.exports = Example;
```

## 3. Upstream behavior to preserve

`ExternalJSExtension` (shared by converters and extensions):

- scans the folder for `.js`, `.cjs`, `.mjs`; skips
  `.tmp-ed42d4f2-*`; loads every valid file;
- invalid files are renamed `*.invalid` and logged, not retried every start;
- `bridge/request/<kind>/save` validates `{name, code}`, writes the file,
  imports it, loads definitions/extensions, re-resolves definitions and
  republishes;
- `bridge/request/<kind>/remove` deletes the file, removes the module effects,
  re-resolves and republishes;
- edits are hot: no process restart;
- `bridge/converters`/`bridge/extensions` are retained arrays of
  `{name, code}`;
- converters may import `zigbee-herdsman-converters`, `zigbee-herdsman` and
  Node builtins; upstream symlinks `node_modules` beside the data directory.

## 4. External converter plan (P0)

### E1 — Multiple modules and deterministic ordering

- Replace `LazyStartupConfig.external_path: Option<PathBuf>` with a list;
  keep a one-path compatibility option (`Z2M_CONVERTER_EXTERNAL`).
- Collect every `.js`/`.cjs`/`.mjs`, skip `.tmp-ed42d4f2-*` and `*.invalid`,
  sort by filename; record the source module name on prepared definitions.
- Extend runtime `findDefinition` to search external modules in deterministic
  order with per-module caches. Verify first-match/override semantics against
  upstream (two modules defining the same model).
- Remove the `multiple external converters are not supported by the lazy
  runtime` startup error.
- Tests: 0/1/2/many modules, duplicate model/zigbeeModel, broken module
  isolated, precedence over package definitions.

### E2 — CJS/ESM loading and import policy

- Verify `.mjs` behavior. The executor uses a CommonJS
  `new Function(exports, require, module, __filename, __dirname, source)`
  wrapper; ESM `import`/`export default` is not transformed. Add an
  ESM-to-CJS transform for the converter subset (default/named exports) or
  reject `.mjs` explicitly until implemented.
- Test the upstream assets: CJS and MJS `mock-external-converter` (imports
  `node:path` and `zigbee-herdsman-converters/lib/modernExtend`).
- Import policy: allow host builtins, `zigbee-herdsman`,
  `zigbee-herdsman-converters` self-imports and relative files under the data
  directory. Reject arbitrary npm packages with an explicit error; do not
  implement the upstream `node_modules` symlink.
- Bound module size, parse/eval time and definition count.

### E3 — Save/remove MQTT API and hot reload

- Add `converter/save` and `converter/remove` to the bridge request dispatch.
- Validate `{name, code}`: extension whitelist, no path separators, size limit;
  write atomically (temp file + rename).
- Load the new module before replacing old definitions; on syntax/load error
  keep the previous definitions and quarantine the file as `.invalid`.
- Re-resolve device definitions (equivalent of upstream
  `resolveDevicesDefinitions(true)`) and dispatch exposes/devices changes
  without a process restart. Do not re-interview devices just because a
  converter changed.
- Publish `bridge/converters` after every successful save/remove and publish
  `bridge/response/converter/save|remove`.
- Remove definitions on delete; never touch package definitions.
- Tests: edit/reload, invalid code, unknown name, removing an active module,
  duplicate models, restart persistence.

### E4 — Invalid/quarantine, limits and rollback

- Rename invalid files to `<name>.invalid`, log path/error, do not retry.
- Keep the last valid in-memory definitions if a save fails.
- `advanced.enable_external_js: false` disables load, save and remove.
- Add a startup trust warning and documentation pointer.
- Bound file count, total bytes, per-module bytes, eval time and memory; a
  failed module must not take down the converter worker.

### E5 — Acceptance

- Port/adapt the 14 upstream `externalConverters.test.ts` cases (CJS/MJS,
  multi-file, edit, save/remove, invalid payload/code, disabled).
- Node/Rust differential: same external module yields the same definition
  list, host calls and `bridge/converters` payload.
- Lytko keeps working; two external modules load deterministically.
- No arbitrary filesystem/network/process access in the external realm.

## 5. External extensions — decision

Recommended for the first release: **keep external extensions explicitly
unsupported** and return a clear, documented error. Upstream extensions need
mutable bridge objects and arbitrary imports; that is a different product and
security surface.

If required, the only realistic alternative is a **restricted v2 extension
API**, not upstream compatibility:

- constructor receives a documented subset: `mqtt.publish` (bounded),
  `logger`, read-only settings snapshot, filtered event subscription and a
  read-only device/state summary;
- no `zigbee` mutation, no `publishEntityState` bypass, no arbitrary npm
  imports, no fs/network/process;
- class `start`/`stop`, one bounded realm per extension or a shared restricted
  realm, timeout and memory limits;
- clear errors when an extension uses unsupported objects;
- tests with the two upstream mqtt-only example classes and negative tests for
  `zigbee`/`state` access.

Estimate: **10–15 developer-days**; still does not run arbitrary upstream
extensions. Decide only after converters and OTA are stable.

## 6. Security and non-goals

- External converters remain operator opt-in and trusted; the host exposes no
  fs, network or process access and no arbitrary npm modules.
- External extensions are not supported in the first release; a restricted API
  is a separate decision.
- No claims of running arbitrary upstream extension modules or arbitrary npm
  dependencies.
- Do not weaken the converter artifact trust root or the single-module host
  restrictions.

## 7. Test and evidence plan

| Area | Upstream evidence | Rust target |
|---|---|---|
| Converters CJS/MJS | 14 extension cases + assets | runtime/bridge tests + Node differential |
| Multi-file/order | upstream multi asset + edit case | deterministic order and conflict tests |
| Save/remove | upstream save/remove/error cases | MQTT request/response fixtures |
| Extensions (optional) | 13 cases + assets | restricted-API tests only |

## 8. Effort and open decisions

- E1–E5: **10–13 developer-days** (2–3 weeks).
- Restricted extensions (optional): **10–15 developer-days**.

Open decisions:

- ESM: transform the converter subset vs reject `.mjs` until proven.
- External extension scope: defer (recommended) vs restricted v2.
- Whether `Z2M_CONVERTER_EXTERNAL` remains a single-file override when the
  directory contains multiple modules.
- Exact duplicate-model precedence and whether a conflict is a startup error.
