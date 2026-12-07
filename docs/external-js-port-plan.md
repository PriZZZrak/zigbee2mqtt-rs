# External JS port plan

Status: **E1–E5 implemented offline and accepted (2026-12-07).** External
extensions remain explicitly unsupported. OTA is tracked separately in
[the OTA port plan](ota-port-plan.md).

This plan covers external converter lifecycle: multiple CommonJS modules,
deterministic duplicate precedence, transactional MQTT save/remove, hot reload
and startup quarantine. External extensions are a separate, rejected surface.

## 1. Accepted decisions

1. **ESM:** real ES Modules are not supported. `.mjs` and `.js` files that use
   `import`/`export` return a clear `unsupported ESM` error. No transpiler is
   written. `.js`/`.cjs` are loaded as CommonJS.
2. **Hot reload is transactional:** the new module set is loaded and validated
   first; only then is it activated and the registry swapped. Any failure keeps
   the previous working definitions. The old file is not removed until commit.
3. **MQTT save/remove** is compatible with upstream. Loading is gated by
   `advanced.enable_external_js`. Names, paths and symlinks are checked; writes
   stay inside `<data>/external_converters`. No additional local-network
   security infrastructure is introduced.
4. **Lytko:** the old `Z2M_CONVERTER_EXTERNAL` setting is not required. Lytko
   is configured through the normal external-converter directory and must keep
   working; this is covered by the existing Lytko lazy-runtime tests.
5. **Duplicate-model precedence** follows pinned Node.js Zigbee2MQTT:
   external definitions are added with upstream `addExternalDefinition`
   semantics (later file/definition first), external candidates precede package
   candidates, fingerprint priority wins, then the first matching
   `zigbeeModel`. There are no custom Rust selection rules.
6. **External extensions:** not implemented. Requests return the explicit
   error `External extensions are not supported`; the host API is not widened.

## 2. Current behavior

| Surface | Behavior |
|---|---|
| External converters | Every `.js`/`.cjs` in `<data>/external_converters`, sorted by filename; invalid files renamed `*.invalid`; `.mjs`/ESM rejected |
| Runtime lookup | External definitions registered into the pinned converter package with `addExternalDefinition`; per-device allowlist search with fingerprint priority |
| `bridge/converters` | Retained `{name, code}` array refreshed after startup/save/remove |
| `bridge/request/converter/save` | Gate, payload validation, temp write, worker validation, atomic commit, registry rebuild, response |
| `bridge/request/converter/remove` | Gate, symlink/path validation, backup rename, reload/rebuild, delete backup on success |
| `bridge/request/extension/*` | Explicit unsupported error |
| Hot reload | New JS module set and registry prepared before activation; old set restored on failure |
| Restart | Files are ordinary data-directory files; startup reloads and quarantines invalid files |

## 3. Implementation evidence

### E1 — Multiple modules and precedence

- `startup.rs` scans all external modules and sorts by filename.
- Bootstrap `registerExternal`/`selectExternalDefinition` loads modules in
  filename order, registers via `pkg.addExternalDefinition` and searches the
  reverse registration order (upstream unshift semantics).
- `dispatcher.rs` prepares external and package definitions per paired device
  and inserts external definitions first into `DefinitionRegistry`; upstream
  fingerprint priority then selects the final definition.
- Tests:
  - `external_converters::multiple_modules_and_duplicate_precedence_match_load_order`
  - `external_precedence` against pinned `zigbee-herdsman-converters`
    26.125.0 fixture `tests/fixtures/external_precedence.json`.
  - `tsx tools/oracle/generate-external.mjs` regenerates the pinned Node
    fixture; `cargo test -p z2m-rs --test external_precedence` reads it.
  - Existing Lytko multi-model tests in `lazy_dispatch.rs`.

### E2 — CommonJS and import policy

- `.mjs` and ESM-looking `.js` produce `unsupported ESM` before evaluation.
- Bootstrap `makeRequire` allows node builtins, `zigbee-herdsman`,
  `zigbee-herdsman-converters` and relative files under the allowed external
  directory; arbitrary bare npm imports are rejected explicitly.
- Module reads are restricted by the runtime `AllowedFiles` sandbox, including
  the external directory even before the first file is created.
- Tests: `external_converters::esm_and_invalid_reload_keep_previous_module_set`.

### E3 — MQTT save/remove and hot reload

- Bridge dispatch adds `converter/save` and `converter/remove`; external
  extension requests are errors.
- `converter/external.rs` implements transactional file handling:
  - name/extension/symlink/path validation;
  - temp file write and worker `externalValidate`;
  - atomic rename only after validation;
  - registry rebuild before success;
  - async rollback that reloads the previous JS module set, rebuilds the
    registry and verifies the worker-reported module names, registry result and
    restored file set; failures are reported instead of silently ignored;
  - a process-wide async update lock serializes concurrent save/remove.
- Registry rebuild prepares external and package definitions outside the
  registry lock, then swaps `DefinitionRegistry` and re-resolves devices.
- Existing in-flight converter jobs hold their prepared `DefinitionRef` and
  complete; new reports see the committed set.
- Tests:
  - `external_mqtt::mqtt_save_remove_and_disabled_extension_error`
  - `external_converters::transactional_save_and_remove_files_and_registry_survive`
  - `external_converters::hot_reload_during_reports_does_not_lose_messages`
  - `external_converters::failed_prepare_keeps_previous_registry_and_file`
    (checks the old converter actually converts a report after rollback)
  - `external_converters::concurrent_save_and_remove_are_serialized`.
  - `external_converters::saved_converter_reloads_after_restart`.

### E4 — Quarantine, limits and rollback

- Invalid startup modules are renamed `<name>.invalid` and logged.
- Save validation failure leaves the old file and registry untouched.
- Rebuild failure restores the previous file and reloads the previous module
  set.
- Code size is capped (1 MiB), module count/read/eval remain bounded by the
  existing sandbox/worker limits.
- `advanced.enable_external_js: false` disables load, save and remove.

### E5 — Acceptance

| Required check | Evidence |
|---|---|
| Multiple external converters | `external_converters` multi-module test; startup scan unit tests |
| Conflicting definitions + Node differential | `external_precedence` fixture generated from pinned 26.125.0 |
| MQTT converter/save/remove | `external_mqtt` test (success, disabled, unsupported extension) |
| Hot reload during Zigbee reports | `hot_reload_during_reports_does_not_lose_messages` |
| Failed prepare keeps registry | `failed_prepare_keeps_previous_registry_and_file` (registry, file and actual conversion) |
| Concurrent save/remove | `concurrent_save_and_remove_are_serialized` |
| Converters persist after restart | `saved_converter_reloads_after_restart` (save, shutdown, new dispatcher, reload/prepare) |
| Lytko works | Existing `lazy_dispatch` Lytko/multi-model tests |
| No blocking of other devices | Reports run concurrently with save; worker queues serialize without dropping |
| No message loss on switch | In-flight report completes; subsequent report uses the new definition |

Component commands:

```bash
CONVERTER_ARTIFACT_DIR=target/converter-artifact \
  cargo test -p z2m-rs --test external_converters
CONVERTER_ARTIFACT_DIR=target/converter-artifact \
  cargo test -p z2m-rs --test external_mqtt
cargo test -p z2m-rs --test external_precedence
CONVERTER_ARTIFACT_DIR=target/converter-artifact \
  cargo test -p z2m-rs --test lazy_dispatch
```

CI sets `CONVERTER_ARTIFACT_DIR` explicitly in both the converter-artifact and
package workflows and fails the step if the directory is absent, so these
integration tests cannot silently skip.

## 4. External extensions — rejected

External extensions are not implemented. They require mutable bridge objects
and arbitrary npm imports and would widen the trust boundary beyond the
converter host. `bridge/request/extension/save` and `extension/remove` return
`External extensions are not supported`; `bridge/extensions` is published as an
empty retained array. The converter host API is not extended for them.

## 5. Security and non-goals

- External converters remain operator opt-in and trusted; no arbitrary
  filesystem, network or process access is added.
- Bare npm imports are rejected; only documented host modules/self-imports are
  allowed.
- `.mjs`/ESM is rejected rather than transpiled.
- No external extension runtime, no arbitrary npm module loading and no
  additional management daemon.
- The converter artifact trust root is unchanged.

## 6. Result and deployment proposal

Offline result: **E1–E5 PASS**. Production was not changed.

Proposed deployment (separate approval required):

1. Package the updated `z2m-rs` binary and deploy only in an approved window.
2. Keep `advanced.enable_external_js` enabled only where external converters are
   required (Lytko); otherwise leave it off.
3. Place Lytko (and any other operator converters) as `.js`/`.cjs` under
   `/etc/zigbee2mqtt/external_converters`; do not create `.mjs` files.
4. Verify at startup: `bridge/converters` contains the expected files, Lytko
   devices resolve, and a normal report is converted.
5. Exercise `converter/save` and `converter/remove` on the test device set,
   confirm the response topics and that other devices keep reporting.
6. Restart once and confirm converters reload from disk.
7. Rollback: restore the previous binary and the previous
   `external_converters/` directory; no Zigbee NV/PAN/channel/key changes are
   involved.
