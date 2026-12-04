# Converter coverage plan

Status: **planned.** This is the follow-up plan after the host API scanner,
shims and differential replay in [host API coverage](host-api-coverage.md).
It tracks the remaining converter-facing gaps; it does not claim parity.

Priority order is explicit: **P0 is required for the Yandex family.** Other
items are ordered by expected impact.

## Current baseline

- Pinned catalog: `zigbee-herdsman-converters 26.125.0`.
- Host API scanner: 41 methods, 40 implemented, 0 missing, 1 explicitly
  unsupported (`device.interview`); 25 properties, 0 missing.
- Differential fixture `tools/virtual-node/fixtures/host-api-families.json`
  matches Node/Rust for Bitron, Schneider, Livolo and generic ZCL commands.
- `saveClusterAttributeKeyValue` persists on the Rust endpoint and is carried
  into later job device specs.
- CI gates: host API `--check` and the four-family differential.

## P0 — `device.interview` for Yandex (required)

Yandex definitions (`YNDX_00537`, `YNDX_00538`, `YNDX_00531`, `YNDX_00532`)
use `reinterview()`: on `deviceAnnounce` they `await device.interview(true)`,
then bind every endpoint that supports output `genOnOff`, then publish updated
state. Sunricher uses `device.interview()` in configure after a model-ID change.

Today the shim rejects explicitly. Yandex will not complete its announce
workaround until this is implemented.

Requirements:

- A bounded bridge-controlled interview request; never run
  `StartCommissioning`/`beginRestore` and never change NV/PAN/channel/keys.
- The bridge event loop and MQTT publishing must stay responsive.
- The JS worker must not be blocked for all devices for the full interview.
  The current `max_concurrent_jobs = 1` makes a naive `await` a global stall;
  the design needs a long-running lane (or an interview host request that does
  not occupy the single JS worker) plus a per-job timeout override.
- The converter must see success only after the interview completes; on
  timeout it must receive an explicit error so Yandex can log and skip binds.
- A `deviceAnnounce` must not trigger an unbounded interview loop; reuse the
  existing announce debounce/route-discovery policy.
- Offline tests: mock controller interview success and timeout; Yandex
  `deviceAnnounce` case with output-cluster binding; Sunricher model-change
  configure case.
- Live acceptance only in an authorized maintenance window; a passive run is
  not sufficient for interview behavior.

Open design decision: the exact timeout and whether the JS job waits on a
bridge-owned completion signal or on a detached request with a bounded grace.
Do not implement until the timeout/worker policy is agreed.

## P1 — ZCL catalog coverage scanner

Host API coverage does not prove that the Rust ZCL catalog has every cluster,
attribute, command and data type used by the converters.

- Scan `dist/devices`, `dist/lib` and `dist/converters` for cluster names/IDs,
  attribute names/IDs, command names/IDs and data types.
- Compare against `crates/zigbee-apiarist/src/zspec/zcl/definition/clusters.json`
  and the Rust catalog.
- Report missing clusters/attributes/commands/types with call counts and
  `file:line` examples; baseline known gaps and gate new ones in CI.
- Add a differential case for at least one definition using a Rust-missing
  cluster; fix the catalog or record an explicit unsupported outcome.

Acceptance: scanner + baseline; no new converter-used ZCL member is missing
without an explicit baseline entry.

## P1 — Node builtin/module coverage scanner

The Schneider replay exposed `node:crypto` at module load. Scan imports in the
pinned converters and herdsman:

- `require(...)` / `import ... from` specifiers;
- `node:*` and bare builtin names;
- dynamic imports if any.

Compare with `builtins` in `crates/converter-runtime/assets/bootstrap.js`.
Report missing modules and add shims where safe. AES/random primitives may
stay explicit unsupported; module load must still succeed so an unrelated
definition is not rejected.

Acceptance: scanner + baseline; every import resolves, or is an explicit
unsupported module with a clear error only when called.

## P1 — `device.save()` and device-state persistence

`device.save()` is currently a no-op. `saveClusterAttributeKeyValue` persists,
but converters that mutate device fields (for example Moes `ZTS-EU_*` /
`ZS-EUB_*` set `device.powerSource = "Mains (single phase)"`) lose the change
after the job.

- Define which device fields may be persisted (at minimum `powerSource`,
  genBasic version fields; no network identity changes).
- Add a `save` host operation that applies the allowed fields to the Rust
  `ZhDevice`; keep `endpoint.save()` delegating to it.
- Add a Moes configure differential and a cross-job assertion that the field
  survives into the next device spec.
- Explicitly reject attempts to change PAN/channel/network key/NV.

Acceptance: Moes configure differential MATCH and a Rust post-configure
assertion; no network identity mutation path exists.

## P2 — Differential expansion

Current coverage is four configure/set cases. Add:

- `fromZigbee.metering` after Bitron configure with persisted
  multiplier/divisor (cross-job persistence).
- Moes configure with `device.powerSource`/`save`.
- Yandex `deviceAnnounce` onEvent after P0.
- One Tuya/Lumi onEvent case to cover the event path.
- Explicit `device.interview` timeout/error case.

Acceptance: Node/Rust `MATCH` for every case, plus a deliberate failure case
that matches the explicit error.

## P2 — Runtime unknown host-op metrics

Unknown host operations currently return an error and appear in
`host_result` diagnostics. Add:

- a counter for unknown host operations (and optionally per-op latency);
- exposure through `bridge/health` or a bounded diagnostics event;
- no payload retention and no blocking.

Acceptance: an offline test submits an unknown op and observes the counter;
production diagnostics show the same count.

## P3 — Multiple external converters

The lazy runtime accepts one external module; upstream loads every `.js` file
from `external_converters`. This is a documented scope limit.

- Decide whether to support several external modules via a merged definition
  array, multiple realms, or an explicit operator error.
- Preserve the single-module trust boundary and the existing verification
  rules.

Acceptance: either multiple modules load deterministically or the bridge
reports an actionable, documented error before starting.

## P3 — HA device trigger picker

The current workaround is `homeassistant.legacy_action_sensor: true`. The
action device triggers are published and accepted by HA's MQTT debug info but
do not appear in the automation device picker on HA 2026.11.

- Compare the exact retained trigger payload with the HA MQTT device-trigger
  schema and the pinned Zigbee2MQTT output.
- Check whether HA filters the unsupported `type: "action"`/`subtype: "single"`
  combination in its picker.
- Do not change the published contract without evidence; the legacy action
  sensor remains the supported operational workaround.

Acceptance: a documented root cause, or an explicit note that this is an HA
frontend limitation and the legacy sensor is the supported path.

## Non-goals

- OTA, Green Power, touchlink and full group/scene parity are outside this
  plan.
- No hardware acceptance is implied by offline scanners or replay.
- No production deployment without a separate operator-approved window.
