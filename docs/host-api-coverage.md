# Converter host API coverage

Status: **scanner, converter shims, differential replay and CI gates
implemented; `device.interview` runs on the bridge interview lane (P0 for
Yandex).** This is the tracker for the converter host surface used by the
pinned `zigbee-herdsman-converters` catalog. It does not claim parity; it lists
what the pinned converters call and what the Rust/QuickJS host currently
provides.

Follow-up work is tracked in [converter coverage plan](converter-coverage-plan.md).

## Why

A converter can be valid JavaScript and still fail at runtime because the host
shim lacks a method or property. Two recent examples were
`Device.addCustomCluster` and the ZCL `BUFFER` decoder; both were host-level
gaps that affected a whole device family, not one definition.

A static pass over the catalog finds statically visible calls. It is necessary
but not sufficient: aliases, computed names, option semantics, return shapes,
timeouts, ordering and side effects still need differential replay.

## Scope

- Pinned package: `zigbee-herdsman-converters 26.139.0`.
- Source scanned: `dist/devices/*.js` (the packaged form; no dependency on the
  TypeScript source tree being present).
- Host receivers: `device`, `endpoint`, `coordinatorEndpoint`, `entity`,
  `msg.device`, `meta.device`, `event.data.device`, `data.device`, and simple
  aliases created with `const`/`let`/`var`.
- Recorded: method calls (`receiver.method(...)`) and member reads
  (`receiver.property`).
- Compared against `tools/host-api/inventory.json`, which mirrors the
  `bootstrap.js` device/endpoint shims and the transport operations.

## Plan

1. **Scanner and baseline (done).**
   - Add `tools/host-api/scan.mjs`.
   - Generate `target/host-api-coverage.json` and a Markdown summary.
   - Commit the inventory and a baseline of known-missing methods.
   - `--check` fails when a converter starts using a new missing method that is
     not in the baseline, so coverage cannot silently regress.
2. **Triage.**
   - Sort missing methods by call count and device families.
   - Separate core state paths (`fromZigbee`/`toZigbee`) from configure/onEvent
     only paths.
   - Record the decision for each missing entry: implement, explicit
     unsupported, or not applicable (controller-only API).
3. **Implement high-value gaps (done for the catalog surface).**
   - Each host method gets an offline test through the real dispatcher.
   - Prefer local/no-network operations first (`saveClusterAttributeKeyValue`,
     `supportsOutputCluster`, `report` semantics) before controller operations
     (`interview`, OTA, remove-from-network).
   - Update the inventory and remove the implemented entries from the baseline.
4. **Differential replay (done for the affected host families).**
   - Replay representative converter cases through the Node oracle and the
     Rust dispatcher (`tools/virtual-node`).
   - A method can be present but semantically wrong; only replay catches that.
5. **Runtime unknown-op logging (transport fallback already returns and logs
   the unknown operation through `host_result`).**
   - Record host operations that reach the transport without a handler.
   - Use production diagnostics to prioritize real device families.

## Acceptance

- The scanner runs offline against the pinned package and produces a stable
  JSON report.
- The baseline is committed; `--check` passes on the current catalog.
- Each implemented host method has a test that exercises the converter-facing
  call, not just the Rust helper.
- Differential replay covers the touched converter families.
- No claim of full host parity; the report states what is still missing.

## Current report (pinned 26.139.0, 2026-12-11)

Generated with `tools/host-api/scan.mjs` over `dist/devices`, `dist/lib` and
`dist/converters`:

| metric | value |
|---|---:|
| method calls | 5495 |
| distinct methods | 41 |
| implemented methods | 41 |
| missing methods | 0 |
| explicitly unsupported | 0 |
| property reads | 1026 |
| distinct properties | 25 |
| missing properties | 0 |
| dynamic calls | 0 |
| parse errors | 0 |

Implemented in the first slice:

- device metadata: `powerSource`, `applicationVersion`, `stackVersion`,
  `hardwareVersion`, `zclVersion`, `dateCode`, `softwareBuildID`,
  `interviewState`, `lastSeen`, `linkquality`, `checkinInterval`,
  `skipDefaultResponse`;
- endpoint: `profileID`, `deviceID`, `clusters`, `supportsOutputCluster`,
  `saveClusterAttributeKeyValue`, `getClusterAttributeValue`, `save`,
  `addBinding`, `hasBind`, `getBindIndex`, `report`, `writeStructured`,
  `readReportingConfig`, `zclCommand`, `zclCommandBroadcast`.
- `device.genBasic` is populated from the Rust genBasic map (not an empty
  object), so converters that read `genBasic.swBuildId`/`appVersion` behave
  like upstream.
- `device.save()` applies an allow-list to the Rust device: `powerSource`,
  `applicationVersion`, `stackVersion`, `hardwareVersion`, `zclVersion`,
  `dateCode`, `softwareBuildID`, `modelID`, `meta` and endpoint input/output
  cluster lists. Network identity fields (IEEE, network address,
  PAN/channel/network key) and unknown fields are rejected explicitly.
  `crates/z2m-rs/tests/device_save.rs` checks the cross-job device spec;
  `host_api` checks the identity rejection.
- `saveClusterAttributeKeyValue` persists on the Rust endpoint `clusters` map
  (not only inside the configure job); subsequent device specs carry it, so
  `fromZigbee.metering` can read multiplier/divisor. Covered by the
  `endpoint_transport` persistence test.

`device.interview(ignoreCache)` runs through a bridge-owned interview lane:

- `Zigbee::request_interview` resolves the `ZhDevice` and calls
  `Device::re_interview(ignore_cache)` on a detached Tokio task;
- the lane allows one interview at a time, coalesces concurrent requests for
  the same device and applies a cooldown (`Z2M_INTERVIEW_TIMEOUT_SECS` default
  60 s, `Z2M_INTERVIEW_COOLDOWN_SECS` default 10 s);
- the dispatcher moves `interview` host operations off the serial host loop,
  and the runtime keeps jobs waiting on a host operation bounded by
  `interview_host_timeout` instead of the 10 s job timeout;
- the converter sees success only after the interview completes and an
  explicit `interview of '<ieee>' timed out after N s` error on timeout;
- production sets `max_concurrent_jobs` (default 4) so another device's
  reports are not queued behind an awaiting interview.

Covered by `crates/z2m-rs/tests/interview.rs` (success, timeout, Yandex
announce + output-cluster bind, Sunricher model-change configure, report while
interviewing) and the lane unit tests in `converter/interview.rs`.

The baseline is now empty: a new missing member fails `--check` immediately.

## Differential replay

`tools/virtual-node/fixtures/host-api-families.json` replays the affected
families through both the pinned Node stack and the Rust dispatcher
(`tools/host-api/differential.sh`):

| case | host surface | verdict |
|---|---|---|
| `bitron-av2010-25-configure` | `saveClusterAttributeKeyValue` + reporting | MATCH |
| `schneider-cctfr6700-temperature-report` | `endpoint.report` | MATCH |
| `livolo-ti0001-cover-open` | `endpoint.writeStructured` | MATCH |
| `generic-zcl-command` | `endpoint.zclCommand` | MATCH |
| `moes-zts-eu-1gang-configure` | `device.save()` + identity fields | MATCH |
| `bitron-av2010-25-metering-after-configure` | configure→fromZigbee sequence; persisted multiplier/divisor (energy 12.34) | MATCH |
| `yandex-yndx-00537-device-announce` | `device.interview(true)` + output-cluster binds | MATCH |
| `moes-zts-eu-1gang-device-announce` | Tuya `onEvent` path | MATCH |
| `sunricher-model-change-interview-timeout` | deliberate `device.interview` timeout error | MATCH |

The replay also exposed and fixed a module-loader gap: herdsman's
`zspec/utils` imports `node:crypto` at load time. The converter host now
resolves `node:crypto`/`crypto` with an explicit unsupported primitive rather
than failing the whole definition import.

RTI Tek `readReportingConfig` is covered by the converter-facing
`host_api`/transport tests; its full configure path also performs unrelated
product-name reads. Bosch `zclCommandBroadcast` is only referenced by an
extend that no pinned definition currently selects, and is likewise covered by
the transport test.

`endpoint.id`/`endpoint.endpointID`/`endpoint.groupID` fallback probes in
shared helpers are explicitly ignored: they are for Group/other entity shapes,
not the Endpoint API.

Run:

```sh
node tools/host-api/scan.mjs \
  --out target/host-api-coverage.json --md target/host-api-coverage.md
node tools/host-api/scan.mjs --check tools/host-api/baseline.json
```
