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

Decision: **the interview is a separate bridge-owned low-priority job/branch,
not work on the main converter worker or the bridge event loop.** This follows
the operator decision of 2026-12-04.

Prior debt: **PERF-001** (manual pairing). `prepareDefinition` on the single
shared JS worker delayed one report by up to **0.94 s** (300 samples, 40
overlapping a 120 ms/module Tuya download; p50/p95 unchanged at
2.90/8.35 ms baseline vs 2.81/5.60 ms during pairing; max 932 ms). The earlier
decision was to accept that spike, not add a second JS worker. A full interview
is much longer — the CP-12 HIL measured **29.35 s** for
`bridge/request/device/interview` — so putting a full interview on the same
worker would repeat the debt at a far larger scale. It must not.

Requirements:

- A bounded bridge-controlled interview request; never run
  `StartCommissioning`/`beginRestore` and never change NV/PAN/channel/keys.
- Run the interview in a **dedicated low-priority bridge job/lane**; the main
  converter worker, MQTT publish path and bridge event loop must keep serving
  reports and requests while it runs.
- The converter must see success only after the interview completes; on
  timeout it must receive an explicit error so Yandex can log and skip binds.
- Do not put the full wait inside the single converter worker. If the JS API
  must await, use a bridge-owned completion signal whose wait does not occupy
  the worker, or split the API into start + completion event.
- A `deviceAnnounce` must not trigger an unbounded interview loop; reuse the
  existing announce debounce/route-discovery policy and serialize per device.
- Offline tests: mock controller interview success and timeout; Yandex
  `deviceAnnounce` case with output-cluster binding; Sunricher model-change
  configure case; a report submitted while the interview is running must not
  wait for the interview.
- Live acceptance only in an authorized maintenance window; a passive run is
  not sufficient for interview behavior. Measure report latency, health/HTTP
  response and RSS during the interview (CP-12 pattern).

Open design detail: the exact low-priority scheduling primitive (separate
queue/task vs a dedicated worker lane) and the bounded completion signal. Do
not implement until the scheduler shape is agreed and the benchmark gate below
passes.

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

## Post-plan benchmark gate

After the plan's implementation (especially the P0 interview job), rerun the
existing measurements and record them in the evidence directory:

1. `lazy_bridge_probe --mode impact` — report latency while a new definition is
   prepared (PERF-001 shape). Baseline envelope: p50/p95 ~2.90/8.35 ms, max
   932 ms during a 120 ms/module pairing spike.
2. `converter_bridge_probe` report mode — dispatch overhead vs
   [converter benchmark baseline](converter-benchmark-baseline.md).
3. `mem_replay --iterations 100000 --passes 2` — RSS/VmSize/Rust-live/JS-heap
   plateau and zero pending jobs/timers vs [MEM-001](mem-001.md).
4. `cargo test -p converter-runtime --test memory -- --ignored` — the ignored
   memory plateau regression.
5. Golden parity: `runtime_probe` over the 37-case corpus and
   `tools/bench/check_golden.py`; no functional drift.
6. During an authorized interview: report latency, `health_check`/HTTP
   responsiveness and RSS/VmPeak while the interview runs (CP-12 pattern),
   plus a confirmation that the main converter worker is not blocked.

Acceptance: no regression against the recorded baseline on the same host
class, no linear memory growth, and no report/health latency equal to the
interview duration. Record the exact commands, environment and results; do not
claim production acceptance from an offline probe.

## Non-goals

- OTA, Green Power, touchlink and full group/scene parity are outside this
  plan.
- No hardware acceptance is implied by offline scanners or replay.
- No production deployment without a separate operator-approved window.

## Benchmark check 2026-12-04

Environment: x86_64 host, release probes and release `mem_replay`; the ignored
memory regression uses the debug test binary. These numbers are **not**
Routerich acceptance and are not directly comparable to the router tables.

- **Memory plateau (MEM-001 regression):**
  `cargo test -p converter-runtime --test memory -- --ignored`
  passed: RSS 10k/20k/30k/60k = 39.3/39.2/41.1/41.8 MiB, +0.7 MiB from
  30k to 60k. Matches the post-fix plateau (~39–41 MiB), not linear growth.
- **100k + warm 100k replay (`mem_replay --iterations 100000 --passes 2`):**
  pass 1 RSS 48.4 → 51.1 MiB, Rust-live 37.0 → 36.6 MiB; pass 2 RSS
  51.2 MiB, Rust-live 35.9 MiB, JS heap 8.3 MiB flat; pending jobs 0,
  active timers 0; shutdown RSS 33.0 MiB / Rust-live 4.6 MiB. No leak signal.
- **PERF-001 shape (`lazy_bridge_probe --mode impact --iterations 300
  --pair-delay-ms 120`, release):** pairing 1.31 s, all 300 report samples
  overlapped pairing; baseline p50/p95 0.210/0.302 ms, during pairing
  0.193/0.280 ms, max 0.486 ms. No report waited for the pairing job. The
  earlier router debt peaked at 932 ms; this host is faster, so compare the
  shape, not the absolute router number.
- **Bridge report dispatch (`converter_bridge_probe`, release):**
  c1 outer p50/p95 0.214/0.314 ms, JS 0.015 ms, dispatch 0.041 ms;
  c4 outer 0.729/1.070 ms, dispatch 0.325/0.616 ms. The stored x86 report c1
  envelope is 1.62/2.11 ms; current release is below it. The stored table mixes
  release/debug runs, so this is an indicative no-regression check, not a
  speed-up claim.

Conclusion: the host API/differential work did not produce a measured
slowdown or leak in the existing probes. The full post-plan gate above,
especially the interview responsiveness/RSS measurement and the 37-case golden
corpus, must be rerun after the P0 interview job and again before any
production deployment.
