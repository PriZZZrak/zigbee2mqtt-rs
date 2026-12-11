# Converter coverage plan

Status: **implemented offline and live P0 acceptance PASS (2026-12-06).** This is the follow-up plan after the host API
scanner, shims and differential replay in
[host API coverage](host-api-coverage.md). It tracks the remaining
converter-facing gaps; it does not claim parity.

Implementation summary (2026-12-06):

- P0 interview lane implemented, covered by offline tests and accepted live on
  Routerich (converter-triggered interview, 20.687 s, reports/health/RSS
  stayed responsive).
- P1 ZCL catalog scanner, Node builtin scanner and `device.save()` persistence
  implemented with CI gates and baselines.
- P2 differential expanded to nine `MATCH` cases; unknown host-op counter
  exposed in `bridge/health`.
- P3 decisions recorded: one external converter remains the supported shape
  with an explicit startup error for several; the HA trigger picker issue is a
  frontend limitation with matching upstream payloads.
- Post-plan benchmark gate rerun (see the 2026-12-06 section).

Priority order is explicit: **P0 is required for the Yandex family.** Other
items are ordered by expected impact.

## Current baseline

- Pinned catalog: `zigbee-herdsman-converters 26.139.0`.
- Host API scanner: 41 methods, 41 implemented, 0 missing, 0 explicitly
  unsupported; 25 properties, 0 missing.
- Differential fixture `tools/virtual-node/fixtures/host-api-families.json`
  matches Node/Rust for Bitron, Schneider, Livolo and generic ZCL commands.
- `saveClusterAttributeKeyValue` persists on the Rust endpoint and is carried
  into later job device specs.
- CI gates: host API `--check` and the four-family differential.

## P0 — `device.interview` for Yandex (required) — implemented offline

Yandex definitions (`YNDX_00537`, `YNDX_00538`, `YNDX_00531`, `YNDX_00532`)
use `reinterview()`: on `deviceAnnounce` they `await device.interview(true)`,
then bind every endpoint that supports output `genOnOff`, then publish updated
state. Sunricher uses `device.interview()` in configure after a model-ID change.

The shim used to reject explicitly. The bridge-owned interview lane now
implements it; the 2026-12-06 live P0 acceptance completed the Yandex
`device.interview(true)` workaround without stalling reports or HTTP.

Decision: **the interview is a separate bridge-owned low-priority job/branch,
not work on the main converter worker or the bridge event loop.** This follows
the operator decision of 2026-12-04.

Prior debt: **PERF-001** (manual pairing; closed 2026-12-11, see
[backlog](backlog.md)). `prepareDefinition` on the single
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

Open design detail resolved 2026-12-06: a bridge-owned single-slot
`InterviewLane` (`crates/z2m-rs/src/converter/interview.rs`) coalesces requests
per device, applies a cooldown and runs `Device::re_interview` on a detached
Tokio task. The dispatcher moves `interview` host operations off the serial
host loop; the runtime uses `interview_host_timeout` and does not cancel a job
waiting on a host operation at the 10 s `job_timeout`. Production sets
`max_concurrent_jobs` to 4 so another device's reports are not queued behind
an awaiting interview. Offline tests:
`crates/z2m-rs/tests/interview.rs` (success, timeout, Yandex announce + bind,
Sunricher model-change, report while interviewing) and the lane unit tests.

## P1 — ZCL catalog coverage scanner — implemented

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

## P1 — Node builtin/module coverage scanner — implemented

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

## P1 — `device.save()` and device-state persistence — implemented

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

## P2 — Differential expansion — implemented (nine cases)

Current coverage is four configure/set cases. Add:

- `fromZigbee.metering` after Bitron configure with persisted
  multiplier/divisor (cross-job persistence).
- Moes configure with `device.powerSource`/`save`.
- Yandex `deviceAnnounce` onEvent after P0.
- One Tuya/Lumi onEvent case to cover the event path.
- Explicit `device.interview` timeout/error case.

Acceptance: Node/Rust `MATCH` for every case, plus a deliberate failure case
that matches the explicit error.

## P2 — Runtime unknown host-op metrics — implemented

Unknown host operations currently return an error and appear in
`host_result` diagnostics. Add:

- a counter for unknown host operations (and optionally per-op latency);
- exposure through `bridge/health` or a bounded diagnostics event;
- no payload retention and no blocking.

Acceptance: an offline test submits an unknown op and observes the counter;
production diagnostics show the same count.

## P3 — Multiple external converters — decided (keep one module)

The lazy runtime accepts one external module; upstream loads every `.js` file
from `external_converters`. This is a documented scope limit.

- Decide whether to support several external modules via a merged definition
  array, multiple realms, or an explicit operator error.
- Preserve the single-module trust boundary and the existing verification
  rules.

Acceptance: either multiple modules load deterministically or the bridge
reports an actionable, documented error before starting.

## P3 — HA device trigger picker — investigated (HA limitation)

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
   [converter benchmark baseline](evidence/converter-benchmark-baseline.md).
3. `mem_replay --iterations 100000 --passes 2` — RSS/VmSize/Rust-live/JS-heap
   plateau and zero pending jobs/timers vs [MEM-001](evidence/mem-001.md).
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

## Live acceptance result (2026-12-06) — PASS

Authorized maintenance window, production Routerich.

- No Yandex/Sunricher device is paired. A temporary trusted external converter
  preserved the Lytko definitions and gave the paired SZ-T04
  (`0xa4c13887bf43cc0f`, TS0601) a `configure` that calls
  `device.interview(true)`. A normal `deviceInterview` event ran that configure
  (no commissioning, pairing, NV/PAN/channel/key change, OTA or factory reset).
- Direct bridge interview: 89.15 s; converter `device.interview(true)` lane:
  **20.687 s, success** (`host_result {}`), then
  `Successfully configured ... (definition vp0-live6)`.
- During the 20.7 s lane: other-device frame→publish latency 21/21/21 ms
  (p50/p95/max, n=3; whole 90 s window 17/21/27 ms, n=10); HTTP frontend
  2.17/7.15/53.6 ms (p50/p95/max, n=48); `health_check` RTT p50 1020 ms,
  max 1040 ms, unchanged from baseline; VmSize/VmPeak/VmRSS max
  85,992/86,816/62,984 KiB; runtime waiting/pending 0, no host timeouts or
  backpressure, no new failed jobs, no panic.
- Temporary converter, diagnostics control and interview env were removed.
  Production ran `0.1.0-rc22-r6` / `0ec0e7ce` for the P0 acceptance. The
  current deployment is the `0.1.2-rc1` validation build (`0.1.1-r1` is the
  rollback baseline), online with four devices after the test-button removal.
  Evidence: `backups/20261206-p0-live/RESULTS.md`,
  `backups/20261210-deploy-guard/README.md` and
  `docs/release-plan-0.1.2.md`.
- Two defects found by the live run were fixed before acceptance:
  the job budget now restarts after a host result, and the interview timeout is
  plumbed through the service with a derived host deadline.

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

## Implementation results 2026-12-06

- **P0:** `device.interview` host op → `Zigbee::request_interview` →
  `InterviewLane` (single slot, per-device coalescing, 10 s cooldown,
  `Z2M_INTERVIEW_TIMEOUT_SECS` default 60 s). Tests:
  `cargo test -p z2m-rs --test interview` (4 passed) and
  `cargo test -p z2m-rs --lib converter::interview` (4 passed).
- **P1 ZCL:** `tools/zcl-coverage/scan.mjs`; 203 custom clusters classified,
  0 missing clusters/commands/data types, 6 numeric manufacturer attributes
  baselined. CI gate added to `converter-artifacts.yml`.
- **P1 builtins:** `tools/builtins-coverage/scan.mjs`; 30/30 specifiers
  resolved, empty baseline. `node:events`, `fast-deep-equal`, `debounce`,
  `node:os`, `node:perf_hooks`, `node:url` shimmed; `iconv-lite`,
  `@date-fns/tz`, serialport/bonjour/slip/zigbee-on-host and `node:net` are
  explicit load-now/fail-when-called unsupported modules.
- **P1 save:** `device.save()` now sends allow-listed fields (`powerSource`,
  genBasic versions, dateCode, softwareBuildID, modelID, meta) plus endpoint
  input/output clusters; identity fields are rejected. Tests:
  `cargo test -p z2m-rs --test device_save` (cross-job spec) and
  `host_api` (network identity rejection).
- **P2 differential:** `sh tools/host-api/differential.sh` → `MATCH` on all
  nine cases: Bitron configure, Schneider report, Livolo cover,
  generic zclCommand, Moes ZTS-EU_1gang configure+save, a true Bitron
  configure→fromZigbee sequence (energy 12.34 proves the persisted
  divisor/multiplier reached the next job), Yandex deviceAnnounce
  interview+bind, Moes deviceAnnounce onEvent and a deliberate Sunricher
  interview-timeout error.
- **P2 metrics:** `unknown_host_ops()` counter, no payload retention, exposed
  as `bridge/health.converter.unknown_host_ops`; offline test
  `unknown_host_operation_is_counted_without_payload_retention`.
- **P3:** startup keeps the single trusted external module and returns
  `multiple external converters are not supported by the lazy runtime: …`
  (test in `converter/startup.rs`). HA trigger investigation:
  [ha-trigger-picker.md](evidence/ha-trigger-picker.md).

### Post-plan benchmark gate (2026-12-06)

Environment: x86_64 host, release probes, generated `target/converter-artifact`
(dev-local). Not Routerich acceptance.

- `lazy_bridge_probe --mode impact --iterations 300 --pair-delay-ms 120`:
  pairing 1.43 s, all 300 samples overlapped; baseline p50/p95
  0.233/0.326 ms, during 0.228/0.331 ms, max 1.016 ms. No report waited for
  pairing.
- `converter_bridge_probe --mode report --iterations 300`:
  c1 outer 0.210/0.323 ms, dispatch 0.040/0.076 ms, JS 0.013/0.025 ms;
  c4 outer 0.788/1.235 ms, dispatch 0.356/0.695 ms. Within the stored
  envelope (c1 1.62/2.11 ms) and the 2026-12-04 run.
- `mem_replay --iterations 100000 --passes 2`: RSS 52→48 MB pass 1, 52→48 MB
  pass 2; JS heap 8.7 MB flat; pending jobs 0, timers 0; shutdown RSS 33 MB.
  One intentional failing corpus case, no leak signal.
- `cargo test -p converter-runtime --test memory -- --ignored`: passed.
- Golden parity: all 36 scenarios including the five external L101Ze cases,
  `check_golden.py` ok after adding the new `save` host call to the Danfoss
  configure expectation.
- Live interview responsiveness/RSS during an interview: **pending** an
  authorized maintenance window; not claimed from offline probes.
