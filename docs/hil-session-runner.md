# HIL session runner

Status: **tool implemented and tested offline; the 90-minute hardware session
has not been run.** A real run needs separate approval (AGENTS §5, HIL plan
§8).

The runner lives in `tools/hil-runner/` and is documented in its README. It is
a router-side Rust binary (`hil-runner`) built from the same pinned crates as
the bridge (`serde`/`serde_json` only). It drives the already approved
Node→Rust switchover, observes MQTT for a bounded window and restores Node.js.

## Why a separate runner

The 2026-11-27/28 HIL runs were driven manually. They exposed three classes of
failure that must be handled automatically next time:

1. a Rust crash or a lost coordinator left the home without a working bridge;
2. a shell/SSH session was the only deadline owner;
3. a destroyed `/tmp` copy was the only recovery source.

`hil-runner` makes the deadline, rollback and evidence independent of the SSH
session and refuses `/tmp` for backups and reports.

## State machine

```
preflight -> stopping_node -> starting_rust -> running -> rolling_back -> done
                         \-> rolling_back (any fatal error)
```

Preflight verifies: backup directory (non-empty, not `/tmp`) with a valid
`SHA256SUMS` and a `CONFIRMED` marker, report directory (not `/tmp`), free
space (`free_path`, default `/`; 1.5 MiB protected on the 3.8 MiB overlay),
Node.js owns the serial port, no Rust process owns it, configuration/database
hashes are captured. It never deletes a backup; `backup` creates new
timestamped copies and refuses to overwrite an existing one.

During `running` every poll checks: Rust holds the port alone, Node is absent,
`bridge/state=online`, PAN/channel/coordinator unchanged, free space above the
minimum, process RSS below the configured ceiling (96 MiB default), no internal
event-queue drops, and the configuration/database hashes are still the
baseline. Any violation sets a fatal reason and enters rollback.

Rollback: stop Rust, wait until it releases the port, start Node.js if it was
not already running, wait until Node owns the port, `bridge/state=online` and
`bridge/info` reports the coordinator, then compare `configuration.yaml` and
`database.db` with the baseline. `state.json` and `coordinator_backup.json` are
expected to change during Node shutdown and are not invariants.

## Deadline and reboot recovery

- `session-state.json` (atomic rename) holds the phase, deadline, baseline
  hashes and the report snapshot.
- The runner never relies on SSH liveness. A stale/missing
  `orchestrator_heartbeat` produces a note only.
- `hil-runner recover --config ...` reads the state and rolls back an
  interrupted session.
- `hil-runner install-hook` installs the boot hook and enables
  `S99hil-recover`; `hil-runner check-hook` verifies the script, symlink and
  state without touching services. The hook invokes `recover`, which starts
  Node.js if the session was interrupted. It is **not installed** until the
  operator approves the maintenance window; unattended HIL is allowed only
  after `check-hook` passes. The Rust HIL service must stay disabled at boot.
- An already `done` session is returned unchanged.
- `start/status/stop/collect/backup/report` are the operator modes. `start`
  launches the detached session (use it instead of a bare SSH command),
  `stop` writes a stop flag and the runner rolls back, `collect` snapshots
  logs/raw/report with `logread` and `collect.json`.

## Report and evidence

JSON and Markdown separate the counters:

- `raw_rx_total`, `raw_rx_sensor` — raw ZCL frames (target sensor report
  candidates only in the second counter);
- `decoded_events` — target-sensor raw reports that produced a fresh sensor
  MQTT publication;
- `mqtt_publications_total`, `mqtt_publications_sensor` — fresh, non-retained
  MQTT publications;
- `retained_ignored` — retained MQTT replays (Node baseline) excluded;
- `losses` — `raw_rx_sensor - decoded_events`, or `null` when no raw capture
  exists (losses are unknown, not zero);
- `data_quality` — `full`, `mqtt_only` or `insufficient`;
- `internal_drops` — bounded-queue drops; non-zero is a FAIL;
- first temperature/humidity only from the **target `sensor_ieee`**;
- RX→MQTT latency when raw frames exist.

The MQTT capture uses `mosquitto_sub -F '%t\t%r\t%p'`; `%r` is the broker
retain flag. Retained replays are ignored, and a live publication is only
accepted after the Rust session start and a live (non-retained)
`bridge/state=online`. This makes attribution to the active Rust session
explicit. In addition, a live MQTT state is only accepted as fresh sensor
evidence when the bridge recorded a converter-origin `publish` for that
sensor just before it; startup cached state (old Node values) is counted in
`cached_publications_ignored` and never produces PASS.

Verdict rules:

- `PASS` — with raw capture: a target-sensor ZCL report was observed, decoded
  and published, `losses == 0`, rollback verified;
- `FAIL` — fatal condition, a target-sensor ZCL report without a fresh MQTT
  publication, any target-sensor loss, or failed rollback;
- `INCONCLUSIVE` — no target-sensor ZCL report/publication in the window (the
  sleepy sensor is never polled);
- `LIMITED` — MQTT-only evidence: a fresh target-sensor publication exists but
  no raw capture, so RX→decode losses cannot be claimed.

Foreign devices are counted separately and never affect the verdict.

The Rust HIL init must export `Z2M_HIL_EVIDENCE` (e.g.
`/tmp/zigbee2mqtt-evidence.ndjson`) and a bounded `Z2M_HIL_EVIDENCE_MAX`
(4 MiB is enough for a 90-minute window); the runner reads it as `raw_source`
and archives consumed target frames into the durable report directory. The
bridge recorder writes NDJSON with IEEE, endpoint, cluster, message type, TSN,
manufacturer code, raw hex and decoded data; it never blocks the event loop.

Evidence: timestamped `report/events.ndjson` (frames with IEEE, endpoint,
cluster, messageType, TSN, manufacturerCode, raw hex; decoded/confirmed
publications; retained/stale rejects; health samples with RSS/VmSize) and
`report/raw-frames.ndjson`. Both rotate at 256 KiB, keep one previous file,
and live in the durable report directory. `collect` snapshots the evidence
without deleting the originals; `recover` leaves it intact across SSH loss or
reboot.

## Offline test matrix

`cargo test -p hil-runner` (mock clock, synthetic environment; 90 virtual
minutes run in milliseconds):

| scenario | expected |
|---|---|
| target sensor report at 65 virtual minutes | PASS, sensor timestamps, latency |
| no report before deadline | INCONCLUSIVE, intermediate check note, rollback |
| raw target report without MQTT | FAIL with the loss stage, losses=1 |
| foreign temperature publication | counters only, INCONCLUSIVE, no sensor timestamps |
| retained target temperature | ignored, INCONCLUSIVE, never PASS |
| MQTT without raw RX | LIMITED, losses unknown |
| Rust crash | FAIL, rollback |
| SSH/orchestrator heartbeat missing | session continues, PASS, note |
| reboot during session (`recover`) | FAIL, Node restored, evidence preserved |
| low disk before/after start | FAIL, no Rust start / rollback |
| Node reappears on the port | FAIL, rollback |
| configuration hash change | FAIL, rollback verification failed |
| backup in `/tmp`, bad checksum | FAIL, no Rust start |
| hung Rust | SIGTERM/SIGKILL of confirmed port holder, rollback |
| event log filling | rotation bounded, no runaway file |
| boot hook install/check | offline temp root, no services touched |
| confirmed backup copies | new timestamped copy, previous copy preserved |

The same matrix is available as
`cargo run -p hil-runner -- simulate --scenario <name>`.

`run` refuses to touch services unless `HIL_APPROVED=1` is set; `recover` is
always allowed because it only restores Node.js.

## Constraints preserved

No device reads/writes, `permit_join`, reporting-interval changes, channel/PAN
or NV writes, `StartCommissioning`, backup restore, OTA or PERF-001 work. The
runner only stops/starts the two services, reads `/proc`/MQTT/disk and hashes
files.
