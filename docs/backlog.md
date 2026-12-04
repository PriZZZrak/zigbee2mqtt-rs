# Backlog

## PERF-001 — report delay during manual pairing (low priority)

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
