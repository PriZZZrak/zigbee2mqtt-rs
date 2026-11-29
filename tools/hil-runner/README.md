# hil-runner

Bounded hardware-in-the-loop session runner for the Rust bridge.

Status: **implemented and covered by synthetic tests; not executed on the
router.** A real 90-minute HIL session needs explicit approval.

The runner switches the router from Node.js to the Rust bridge for a fixed
window, observes MQTT without polling any device, and **always** restores
Node.js. It cannot reconfigure Zigbee: it only stops/starts the two services,
reads `/proc` and MQTT, and checks disk/configuration hashes.

## Safety invariants

- Preflight verifies a non-`/tmp` backup directory with `SHA256SUMS` and a
  `CONFIRMED` marker, free space (1.5 MiB protected on the 3.8 MiB overlay),
  Node.js baseline, the serial-port owner and configuration hashes before
  anything is stopped.
- Node.js and Rust must never hold the serial port together. The runner
  refuses to start if Rust already owns it and aborts if Node reappears.
- Fatal conditions abort immediately and roll back: Rust crash, port lost or
  duplicated, `bridge/state=offline`, PAN/channel/coordinator change, free
  space below the minimum, configuration/database hash change.
- The observation deadline is internal and persisted. Losing SSH does not stop
  the session; a stale orchestrator heartbeat is only a note.
- `recover` (also usable from a boot hook) always stops Rust, waits for the
  port, starts Node.js and verifies online/coordinator/configuration.
- `install-hook`/`check-hook` install and verify the `S99hil-recover` boot
  hook; `check-hook` is covered by an offline temp-root test. `setsid` alone
  is not accepted as reboot recovery.
- No device reads, writes, `permit_join`, reporting changes, channel/PAN
  changes, `StartCommissioning` or NV restore are implemented. The target
  sensor is never polled.

## Build

```sh
cargo build -p hil-runner --release
# aarch64 static:
cargo zigbuild -p hil-runner --release --target aarch64-unknown-linux-musl
```

No new third-party crates: `serde`/`serde_json` only.

## Session config

See `session.example.json`. Important paths:

- `backup_dir` — verified Node backup, **never** `/tmp`;
- `report_dir` — durable reports/state, **never** `/tmp`;
- `node_data_dir` — `/etc/zigbee2mqtt`, hashed before/after;
- `free_path` — overlay root (`/`), not the tmpfs;
- `data_dir` — Rust data directory (may be `/tmp` in the approved HIL setup);
- `rust_service` — the temporary HIL init for the Rust binary;
- `sensor_ieee` — the sleepy sensor whose slow report is expected.

## Operator modes

`start` (detached), `status`, `stop`, `collect`, `backup`, `report`,
`install-hook`, `check-hook`, `recover`; `run` is the foreground worker and
requires `HIL_APPROVED=1`. A lock file prevents two sessions. `collect`
snapshots events/raw/report/`logread` without deleting the originals.

The HIL Rust init (`hil-rust.init.example`) exports `Z2M_HIL_EVIDENCE` to a
tmpfs file and bounds it with `Z2M_HIL_EVIDENCE_MAX`; point `raw_source` at
that file. The runner archives consumed target frames into `report/`.

## Running (only with approval)

```sh
# 1. copy the aarch64 binary and the config
scp hil-runner root@192.168.0.1:/usr/bin/hil-runner
scp session.json root@192.168.0.1:/root/hil/session.json

# 2. start detached; SSH may now drop. HIL_APPROVED=1 is a deliberate gate:
#    `run` refuses to touch services without it.
ssh root@192.168.0.1 \
  'HIL_APPROVED=1 setsid /usr/bin/hil-runner run --config /root/hil/session.json \
     >/var/log/hil-runner.log 2>&1 </dev/null &'

# 3. progress is in /root/hil/report/session-state.json;
#    the final result is report.json / report.md
```

If the host reboots, install `hil-recover.init` (not installed automatically):

```sh
scp hil-recover.init root@192.168.0.1:/etc/init.d/hil-recover
ssh root@192.168.0.1 'chmod +x /etc/init.d/hil-recover; /etc/init.d/hil-recover enable'
```

The hook calls `hil-runner recover`; an already finished session returns
without touching services. Ensure the Rust HIL init itself is **not** enabled
at boot, otherwise it could grab the port before recovery.

## Report

`report.json` and `report.md` contain: session id, start/end/actual duration,
configured window, devices (IEEE/model/definition), incoming/decoded/fresh
counts, losses, first temperature/humidity timestamp, RX→MQTT latency
(min/median/max when a raw source exists), raw frame count, errors, rollback
verification (Node online, coordinator, config unchanged, port owner) and the
verdict:

- `PASS` — with raw capture: a target-sensor (`sensor_ieee`) ZCL report was
  decoded and published, `losses == 0`, rollback verified;
- `FAIL` — fatal condition, target-sensor report without a fresh publication,
  target-sensor loss, or rollback verification failed;
- `INCONCLUSIVE` — no target-sensor raw report/publication inside the window
  (the sensor is never forced to report);
- `LIMITED` — a fresh target-sensor publication exists but no raw capture;
  losses are unknown, never claimed as zero.

Counters are separate: `raw_rx_total`, `raw_rx_sensor`, `decoded_events`,
`mqtt_publications_total`, `mqtt_publications_sensor`, `retained_ignored`,
`internal_drops`, `losses` (`null` without raw) and `data_quality`. Retained MQTT replays are
ignored using `mosquitto_sub -F '%t\t%r\t%p'`; foreign devices never affect
the verdict.

Raw ZCL frames are read from the optional `raw_source` NDJSON. The bridge
recorder writes `{"at":ms,"type":"frame","ieee":"0x…","endpoint":1,
"cluster":"…","messageType":"…","tsn":…,"manufacturerCode":…,"rawData":"hex",
"data":{...}}` when the Rust HIL init exports `Z2M_HIL_EVIDENCE`; the runner
also accepts the legacy `{"at":ms,"ieee":"0x…","bytes":"hex"}` shape and
copies consumed frames to `report/raw-frames.ndjson` for offline replay.

## Offline simulations

All scenarios use a mock clock and an in-process environment; 90 virtual
minutes run in milliseconds:

```sh
cargo run -p hil-runner -- simulate --scenario success
cargo run -p hil-runner -- simulate --scenario no-report
cargo run -p hil-runner -- simulate --scenario no-publish
cargo run -p hil-runner -- simulate --scenario crash
cargo run -p hil-runner -- simulate --scenario disk-low
cargo run -p hil-runner -- simulate --scenario port-conflict
cargo run -p hil-runner -- simulate --scenario hashes-change
cargo run -p hil-runner -- simulate --scenario ssh-drop
cargo run -p hil-runner -- simulate --scenario reboot
```

`cargo test -p hil-runner` covers the same matrix as integration tests.
