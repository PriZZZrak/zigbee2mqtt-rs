# Backlog

## RT-001 — reuse the runtime generation when nothing changed (done in 0.1.2)

**Status: implemented in 0.1.2 (WP6).** A warm start with unchanged artifact,
host, engine, cache and module set reuses the active generation without a new
directory or `active.json` write; changed, missing or resized inputs fall back
to materialization. `lazy_loader` 10/10, `lazy_dispatch` 4/4 and
`converter_bridge` 9/9 pass; see `docs/release-plan-0.1.2.md`.

- **Observed (2026-12-11, Routerich `0.1.1-r1`):** every service start builds a
  new immutable runtime generation
  `state/runtime/generations/gen-<pid>-<sequence>` and rewrites
  `state/runtime/active.json` with `fsync`, even when the package artifact, ABI,
  engine, device database, cache and loaded module set are unchanged. One
  previous generation is kept for shutdown safety, so the steady state is two
  directories (`gen-30570-1` 2.8 MB + `gen-7518-1` 2.6 MB in the snapshot).
  Code: `converter-artifact/src/lazy.rs:235-315` (`materialize_runtime_package`),
  called unconditionally from `converter/dispatcher.rs:166-169`; runtime base
  from `Z2M_CONVERTER_RUNTIME_DIR` (`/etc/zigbee2mqtt-rs/state/runtime`).
  Evidence: `backups/20261211-etc-zigbee2mqtt-rs/README.md`.
- **Decision (2026-12-11):** planned for **0.1.2** (WP6 in
  `docs/release-plan-0.1.2.md`). Reuse the existing generation instead of
  writing a new one when its inputs are unchanged. This is an optimization, not
  a correctness fix: the current design is crash-consistent and bounded.
- **Design:**
  - Write a `runtime.json` marker inside the generation before the staging
    rename with: marker format version, package `artifactId`, host ABI, engine
    and engine version, `zclCatalogSha256`, and the sorted list of loaded module
    ids with their manifest SHA-256. The marker is immutable like the
    generation.
  - On `start_lazy`, compute the same key from the artifact manifest, the cache
    active generation and the startup report. If `active.json` points to a
    generation whose marker matches, verify the referenced `index.js`,
    `models-index.json`, `converters/*.js`, `lib/**/*.js` and
    `devices/<id>.js` exist and match the recorded sizes, then reuse it: no
    staging directory, no new generation, no `active.json` write.
  - Any missing marker, missing file, size mismatch, corrupt JSON, cache
    generation change or network fetch of a new module falls back to the
    existing `materialize_runtime_package` path.
  - A reused generation may come from a previous PID; that is safe because
    generations are immutable. Keep the creator PID in the marker for
    diagnostics.
  - Reuse does not prune. Keep the current "active + previous" rule for
    materialization; pruning stale generations after a safe worker stop stays a
    separate change.
  - Do not hash every file on the hot path: read the marker and `stat` sizes;
    hash only on mismatch or when the marker is absent, then rebuild.
- **Invariants:** no write into an existing generation; `active.json` remains an
  atomic tmp+fsync+rename pointer; a crash before the pointer write leaves the
  old active generation and a staging directory that the next run removes; a
  reused generation never contains a module that is not in the current cache
  active generation.
- **Tests:** unchanged restart creates no new directory and leaves
  `active.json` byte-identical; package/ABI/engine/module-set change rebuilds;
  deleted or resized file rebuilds; corrupt marker rebuilds; interrupted
  materialization recovers; cross-device hardlink fallback; reuse of a
  generation from an earlier PID.
- **Measurement on the target:** bytes written and start latency for a warm
  restart before/after, generation count over several restarts, no RSS or
  converter-load regression.
- **Acceptance:** two consecutive restarts with no changes leave one generation,
  an unchanged `active.json` and clean telemetry; a package or module change
  still produces a new generation; `RUST_TEST_THREADS=1 cargo test --workspace`
  and the external-converter suite pass; evidence recorded under `backups/`.
- **Risks:** the marker can go stale if the cache active generation is pruned or
  replaced independently — the cache `active.json` module hashes are part of
  the key; external tampering with hardlinked files is detected only by the
  size check unless a full-hash mode is added.

## PERF-001 — report delay during manual pairing (closed 2026-12-11)

- **Observed:** one report can wait up to ~0.94 s while `prepareDefinition` of a
  newly paired device occupies the single JS worker. Measured on Routerich
  (2026-11-26): 300 report samples, 40 overlapping a 120 ms/module Tuya
  download; p50/p95 unchanged (2.90/8.35 ms baseline, 2.81/5.60 ms during
  pairing), max 932 ms.
- **Cause:** single-threaded JS realm; the download itself runs on blocking
  threads and does not stall reports.
- **Decision (2026-11-26):** accepted as low-priority technical debt. Do not add
  a second JS worker or complex `prepareDefinition` isolation for this spike.
  The behaviour matches the upstream single-threaded Node event loop.
- **Revisit only if:** repeated/long stalls are measured outside manual pairing,
  or pairing becomes frequent enough to affect SLA. Then evaluate a scheduler
  priority for prepare jobs, not a second realm.
- **Status 2026-12-11 (not closed):** the *full-interview* variant was fixed
  separately by the bridge-owned interview lane (`16cc6e9`); the 2026-12-06 live
  P0 acceptance showed 21 ms p50/p95 for other reports during a
  converter-triggered `device.interview(true)`. Pairing prepare still runs
  through `ConverterDispatcher::pair_device` →
  `prepare_with_locator`/`prepare_with_sources` → `dispatch`, i.e. as a job on
  the single QuickJS worker (`dispatcher.rs:945-991`, `600-652`); the module
  download is now materialized on a blocking thread before that job, and the
  host probe (`lazy_bridge_probe --mode impact --pair-delay-ms 120`) measured a
  0.486 ms max, but the exact manual-pairing scenario has not been re-measured
  on Routerich since the interview-lane change.
- **Closed 2026-12-11 (WP7, `0.1.2`):** measured during a real ZT-B-EU1
  re-pairing on Routerich with `0.1.1-r1`. Unrelated-device report latency:
  baseline p50/p95/max **7/13/20 ms** (n=43), during pairing
  **6/19/29 ms** (n=28). The p95 is below 2× baseline and the max is far below
  200 ms, so no prepare lane is needed. Evidence:
  `backups/20261211-wp7-pairing/RESULTS.md` and `latency.json`.

## ZCL-001 — handled parse failures are recorded as panics (low priority)

- **Observed:** Routerich rc20 (`60702e97`, 2026-12-04): after the Moes
  `ZT-B-EU1` and a Tuya 3-key remote were removed, their `genOnOff` command
  0xFD (`commandTuyaAction`) frames produced 35 `lifecycle: panic` events
  (`Command Id(253) does not exist for cluster 'genOnOff'`,
  `zcl_frame.rs:1234`) between 08:28 and 10:21 UTC. The frames were handled:
  `try_from_buffer` returned the unsupported-command status, the controller
  answered it and kept running. Extracted evidence:
  `backups/20261205-router-logs-extracted/`.
- **Cause:** the codec port signals the upstream `ZclStatusError` with a
  panic. The `try_from_buffer` boundary catches it as intended, but the panic
  hook has already emitted a `lifecycle: panic` line, so an expected parse
  failure looks like a crash in telemetry.
- **Decision (2026-12-05):** accepted as low-priority debt. The catch boundary
  already matches upstream's `try/catch`; converting the codec to `Result`
  would touch every decode call site. `docs/observability.md` now warns that
  caught panics are included in `panic` events.
- **Revisit if:** panic telemetry starts hiding real crashes, or the codec is
  refactored for another reason. Then return a typed error instead of a panic
  and record it as `error` with the upstream status code.

## MEM-002 — native VmSize/RSS growth (pre-existing, open)

- **Observed on 0.1.1** (session `z2m-7518-1796929767109`, retained samples
  08:26–12:44Z): JS heap flat at ~9.1 MB while VmSize rose from 142.2 MB to a
  154.2 MB peak; `memory_guard` restarted the worker at 156.1/158.0 MB VmSize
  (122.9/123.1 MB RSS). Evidence: `backups/20261210-deploy-guard/` and the
  retained diagnostics.
- **Observed on 0.1.2-rc1** (session `z2m-14547-1796993135516`): start
  63.2 MB VmSize / 40.9 MB RSS, 2 h 84.7/61.1, 6 h 109.6/80.9, 12 h
  **138.3/99.3 MB**; heap flat at 8.8 MB. Collector telemetry:
  `backups/20261212-rc1-telemetry/`.
- **RC failure (2026-12-12):** from 09:36 to 12:58 local the guard restarted
  the worker **14 times** at VmSize 152–162 MB / RSS 123–128 MB. The last
  runtime was 157.8/125.2 MB, 31 failed jobs, with `definition index 3 not
  found in nous.js` and `converter runtime closed` errors. At ~13:01 the
  **router self-rebooted**; `htop` showed **90+% used system memory**. The
  pre-reboot kernel log was lost (tmpfs, empty `pstore`). The collector copy
  is preserved; the 24 h RC gate is aborted.
- **Assessment:** the native growth matches the pre-existing 0.1.1 pattern
  (flat JS heap, rising native VmSize/RSS), but it now has confirmed
  system-level impact. It is not a new 0.1.2 regression, yet the RC cannot
  pass a 24 h gate and must not be published as the final package.
- **Decision (2026-12-12):** the earlier "no rollback for the leak alone"
  decision is superseded by the self-reboot. Stop the RC gate; build and verify
  `0.1.2-r1` locally without telemetry, install it in an authorized window,
  and run the 24 h external `/proc`/`bridge/health` test. Keep the RC and
  0.1.1 packages for rollback; do not publish the final package before the
  telemetry-free test.
- **Telemetry-free test result (2026-12-12):** the locally built `0.1.2-r1`
  was installed at 14:36 (PID 13695, baseline 79.1/59.9 MB). It reached
  114.1/93.3 MB at 2 h, 136.6/115.6 at 4 h, and 139.0/117.4 MB with peak
  152.5 MB at 6 h, where the first guard worker restart fired (RSS 123,036 kB).
  Telemetry is ruled out: the leak persists without the diagnostics backend
  and is worse than the RC at 6 h (109.6/80.9). The final package is not
  publishable; the router was rolled back to `0.1.2~rc1-r1` at 20:46. Evidence:
  `backups/20261212-final-local-test/`.
- **Investigation (after 0.1.2):** separate native allocator/QuickJS/MQTT
  retention from diagnostics buffering; compare the telemetry-free build and
  add a bounded native-growth watchdog only if the final build reproduces it.
- **Related:** [MEM-001 replay characterization](evidence/mem-001.md) covers a
  different replay workload; it is not the production leak measurement.
