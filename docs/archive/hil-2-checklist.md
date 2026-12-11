# HIL-2 attended 90-minute checklist

> **Historical / superseded.** Historical checklist for the 2026-11-29 HIL-2 run (verdict PASS). See [HIL readiness and results](../hil-readiness.md).

Status: **executed 2026-11-29, verdict PASS** (see
`docs/hil-readiness.md` §12). The run finished early after a confirmed
target-sensor report; the no-report path was not hardware-exercised.
Requires explicit approval for the maintenance
window and the Node→Rust switchover. No hook is installed and no coordinator
is touched by the preparation steps below.

## 0. Preconditions (record exact values)

- commit: `4a3095a` + MEM-001 fix commit
- binary sha256: `sha256sum /usr/bin/zigbee2mqtt-rs` after the approved ipk
- artifact: manifest sha256, artifactId `z2hc-…`
- Node.js backup: a **new** confirmed copy (`SHA256SUMS` + `CONFIRMED`) on
  durable storage, not `/tmp`; previous copies kept
- overlay free space ≥ 1.5 MiB; report/log budget 256 KiB per file
- Node.js online, all three devices resolve, coordinator/PAN/channel known
- Rust HIL service present but **disabled at boot**
- evidence env in the HIL Rust init: `Z2M_HIL_EVIDENCE=/tmp/zigbee2mqtt-evidence.ndjson`,
  `Z2M_HIL_EVIDENCE_MAX=4194304`
- `hil-runner check-hook` passes if unattended recovery is required;
  otherwise the operator stays present for the whole window
- session config: target sensor `sensor_ieee=0xa4c13887bf43cc0f`, duration
  5400 s, poll 1 s, health 60 s, publish timeout 15 s, min free 1536 KiB,
  max RSS 96 MiB

## 1. Preflight (no service change)

1. `hil-runner backup --config …` → new confirmed copy; verify checksums.
2. `hil-runner check-hook --config …` (or record that attended mode is used).
3. Confirm free space, no Rust process, only Node owns `/dev/ttyUSB0`.
4. Capture `bridge/info`, `bridge/devices`, config/database hashes.
5. Start the runner with `hil-runner start --config …` (detached), not a bare
   foreground SSH command.

## 2. Observation window

- Duration: 90 minutes; health/log sample every 60 s; MQTT/raw poll every 1 s.
- The SZ-T04 sensor is **never polled**; its reporting interval is not changed.
- Success finishes early after the first confirmed target-sensor
  raw→decoded→fresh MQTT publication.
- Foreign device publications are counted separately and cannot produce PASS.
- Retained MQTT values are ignored; only live publications after the Rust
  session start count.
- If a target ZCL report arrives and no publication follows within 15 s:
  FAIL at `fromZigbee -> state -> publish`.
- If no target ZCL report arrives in 90 minutes: INCONCLUSIVE.
- Monitor `status`, `events.ndjson`/health, free space, RSS/VmSize, procd
  restarts, pending/timers.

## 3. Abort conditions (runner does this automatically)

Rust crash or port lost; Node reappears on the port; `bridge/state=offline`;
PAN/channel/coordinator change; free space < 1.5 MiB; process RSS > 96 MiB;
configuration/database hash change; internal event-queue drops; manual
`hil-runner stop`.

## 4. Rollback and evidence

1. Runner stops Rust, waits for the port, starts Node, verifies online,
   coordinator and unchanged `configuration.yaml`/`database.db`.
2. `hil-runner collect` snapshots events/raw/report/`logread` without deleting
   originals; `report.json` + `report.md` contain the verdict.
3. Verify Node online, three devices, fresh reports, port owner, free space.
4. Keep the pre-window confirmed backup; never delete the last confirmed copy.

## 5. Forbidden in HIL-2

No device writes, reporting-interval changes, `permit_join`, bind/
configureReporting, channel/PAN/NV changes, `StartCommissioning`, backup
restore, OTA, scheduler changes. PERF-001 stays deferred.

## 6. Verdict

- **PASS**: raw target ZCL report → decoded → fresh non-retained MQTT
  publication, `losses == 0`, rollback verified.
- **LIMITED**: fresh target publication but no raw capture; not sufficient for
  HIL-2 converter-parity GO.
- **INCONCLUSIVE**: no target ZCL report; the sensor is not forced.
- **FAIL**: any abort condition, loss, or rollback verification failure.
