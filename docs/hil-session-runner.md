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

Preflight verifies: backup directory (non-empty, not `/tmp`), report directory
(not `/tmp`), free space (`free_path`, default `/`), Node.js owns the serial
port, no Rust process owns it, configuration/database hashes are captured.

During `running` every poll checks: Rust holds the port alone, Node is absent,
`bridge/state=online`, PAN/channel/coordinator unchanged, free space above the
minimum, and the configuration/database hashes are still the baseline. Any
violation sets a fatal reason and enters rollback.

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
  interrupted session. `hil-recover.init` is an optional boot hook; it is not
  installed automatically. The Rust HIL service must stay disabled at boot.
- An already `done` session is returned unchanged.

## Report

JSON and Markdown contain: session id; start/end/actual duration/configured
window; devices (IEEE/model/definition); incoming, decoded and fresh MQTT
counts; losses; first temperature/humidity timestamps; RX→MQTT latency
(min/median/max when raw frames exist); raw frame count; errors; rollback
verification; verdict.

Verdict rules:

- `FAIL` — fatal condition, a received report without an MQTT publication, or
  failed rollback verification;
- `INCONCLUSIVE` — no fresh temperature/humidity publication in the window
  (the sleepy sensor is never polled);
- `PASS` — fresh temperature/humidity published and rollback verified.

Raw ZCL frames: optional `raw_source` NDJSON
(`{"at":ms,"ieee":"0x…","bytes":"hex"}`) is copied to
`report/raw-frames.ndjson`; incoming/loss accounting then uses raw frames.
Without a raw source the runner records `incoming = decoded` and says so in
the notes.

## Offline test matrix

`cargo test -p hil-runner` (mock clock, synthetic environment; 90 virtual
minutes run in milliseconds):

| scenario | expected |
|---|---|
| report at 65 virtual minutes | PASS, first temp/humidity set, latency from raw |
| no report before deadline | INCONCLUSIVE, rollback verified |
| raw report without MQTT publication | FAIL, losses=1 |
| Rust crash | FAIL, rollback verified |
| SSH/orchestrator heartbeat missing | session continues, PASS, note |
| reboot during session (`recover`) | FAIL, Node restored, state done |
| low disk before start | FAIL, Rust never started |
| low disk during run | FAIL, rollback |
| Node reappears on the port | FAIL, rollback |
| configuration hash change | FAIL, rollback verification failed |
| backup in `/tmp` | FAIL, no Rust start |

The same matrix is available as
`cargo run -p hil-runner -- simulate --scenario <name>`.

`run` refuses to touch services unless `HIL_APPROVED=1` is set; `recover` is
always allowed because it only restores Node.js.

## Constraints preserved

No device reads/writes, `permit_join`, reporting-interval changes, channel/PAN
or NV writes, `StartCommissioning`, backup restore, OTA or PERF-001 work. The
runner only stops/starts the two services, reads `/proc`/MQTT/disk and hashes
files.
