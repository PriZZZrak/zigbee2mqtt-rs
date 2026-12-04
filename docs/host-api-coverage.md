# Converter host API coverage

Status: **scanner, baseline and converter shims implemented; one controller
operation deliberately deferred.** This is the tracker for the converter host
surface used by the pinned `zigbee-herdsman-converters` catalog. It does not
claim parity; it lists what the pinned converters call and what the Rust/QuickJS
host currently provides.

## Why

A converter can be valid JavaScript and still fail at runtime because the host
shim lacks a method or property. Two recent examples were
`Device.addCustomCluster` and the ZCL `BUFFER` decoder; both were host-level
gaps that affected a whole device family, not one definition.

A static pass over the catalog finds statically visible calls. It is necessary
but not sufficient: aliases, computed names, option semantics, return shapes,
timeouts, ordering and side effects still need differential replay.

## Scope

- Pinned package: `zigbee-herdsman-converters 26.125.0`.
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
4. **Differential replay.**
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

## Current report (pinned 26.125.0)

Generated with `tools/host-api/scan.mjs` over `dist/devices`, `dist/lib` and
`dist/converters`:

| metric | value |
|---|---:|
| method calls | 5302 |
| distinct methods | 41 |
| implemented methods | 40 |
| missing methods | 1 |
| property reads | 934 |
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

Still missing (baseline in `tools/host-api/baseline.json`):

| receiver | method | calls | decision |
|---|---|---:|---|
| `device` | `interview` | 2 | Deferred: controller lifecycle operation. The bridge already interviews on join; a converter-triggered interview needs a bounded controller request and a timeout policy that does not sit inside the 10 s converter job. |

`endpoint.id`/`endpoint.endpointID`/`endpoint.groupID` fallback probes in
shared helpers are explicitly ignored: they are for Group/other entity shapes,
not the Endpoint API.

Run:

```sh
node tools/host-api/scan.mjs \
  --out target/host-api-coverage.json --md target/host-api-coverage.md
node tools/host-api/scan.mjs --check tools/host-api/baseline.json
```
