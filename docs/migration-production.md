# Production migration: Node.js Zigbee2MQTT → zigbee2mqtt-rs

> **Executed 2026-12-02.** This is the cutover and rollback plan. Package hashes
> and `rc4` references in the rehearsal tables describe the 2026-12-01
> rehearsal, not the current release. Current production is the `0.1.2-rc1`
> validation build; see [openwrt packaging](openwrt-packaging.md) and the
> [0.1.2 release plan](release-plan-0.1.2.md).

Status: **executed 2026-12-02.** Rust is the only Zigbee bridge on Routerich;
Node packages and `/opt/zigbee2mqtt` are removed. Production currently runs the
`0.1.2-rc1` validation build; `0.1.1-r1` remains the rollback baseline. Evidence
is in `backups/production-cutover-20261202/` (with a controller copy) and the
recovery procedure remains valid for future rollback/DR.

This plan replaces the temporary Node/Rust HIL switchover with a one-way
migration. The Node oracle stays on the external server only; no Node service
remains on Routerich.

## 1. Prerequisites

- Routerich AX3000, OpenWrt 24.10.x, overlay with at least 12 MiB free after
  removing Node (current package needs ~24.1 MB plus 0.5–1 MB cache/runtime).
- Persistent backup target (USB/extroot/NFS), **never `/tmp`**, with ≥ 16 MiB
  free for the archive and package copies.
- Verified Rust ipk from the signed feed
  (`zigbee2mqtt-rs_<version>_aarch64_cortex-a53.ipk`) and its SHA-256.
- Verified Node ipk set for disaster recovery (all recorded node packages,
  not only `node-zigbee2mqtt`), copied to the external server.
- `mosquitto_sub` **and** `mosquitto_pub` available on the router for a fresh
  `bridge/state` check (a retained Node state is not accepted).
- No pending commissioning, OTA, bind/unbind or reporting change. This plan
  never runs `StartCommissioning`, `beginRestore` or writes NV/PAN/channel/
  network keys.

## 2. External backup (before touching services)

Run on the router:

```sh
export Z2M_BACKUP_ROOT=/mnt/usb/z2m-migration
export Z2M_RUST_IPK=/mnt/usb/z2m-migration/rust/zigbee2mqtt-rs.ipk
export Z2M_NODE_IPK_DIR=/mnt/usb/z2m-migration/node-ipk
sh /root/z2m-migrate.sh preflight
sh /root/z2m-migrate.sh backup
```

`backup` writes a timestamped directory with:

- `data.tar.gz` — `/etc/zigbee2mqtt` (config, database, state, converter cache),
  Node init/config if present;
- `node-ipk/*.ipk` + `node-ipk/SHA256SUMS` and `rust.ipk` when supplied;
- `opkg-installed.txt`, `opkg-available.txt` and `node-packages.tsv`
  (package/version/SHA-256);
- `network-identity.txt` — hashes plus PAN/channel; never the network key;
- `SHA256SUMS` and `CONFIRMED` only after `sha256sum -c` passes.

Copy the whole directory to the external server and verify it there:

```sh
sha256sum -c SHA256SUMS
test -f CONFIRMED
```

The prepared offline bundle is `backups/production-20261130/` (gitignored)
with `MANIFEST.md`, `SHA256SUMS`, `CONFIRMED`, the live data archive, the Node
application archive, all five installed Node ipks, the CI Rust ipk and its
source archive. A verified copy was kept on the controller host during the
cutover; use the repository bundle for local recovery. Do not delete or
overwrite the last confirmed backup.

### Log server connection

```sh
# /etc/zigbee2mqtt-rs/diagnostics.env
Z2M_DIAGNOSTICS=/var/log/zigbee2mqtt-rs/diagnostics.ndjson
Z2M_DIAGNOSTICS_LEVEL=operational
Z2M_DIAGNOSTICS_MAX_BYTES=4194304
Z2M_DIAGNOSTICS_ROTATIONS=3
Z2M_DIAGNOSTICS_RETENTION_DAYS=7
Z2M_TELEMETRY_URL=https://logs.example.net/v1/events
Z2M_TELEMETRY_TOKEN_FILE=/etc/zigbee2mqtt-rs/telemetry.token
Z2M_TELEMETRY_CA=/etc/ssl/certs/z2m-logs-ca.pem
Z2M_TELEMETRY_SPOOL=/tmp/z2m-telemetry.spool
Z2M_TELEMETRY_MAX_BYTES=524288
```

`telemetry.token` is root-only (`0600`) and contains the bearer token without
a trailing command line. The collector must be HTTPS; plain HTTP is refused.
Outbound access to the collector is required only; no inbound router port.
The collector default is `--port 8443 --retention-days 30
--max-session-bytes 268435456`. If the server is unreachable, the bridge keeps
running and increments `telemetry_dropped/failures`; the spool stays bounded.

## 2a. Crash and reboot recovery

The script writes an atomic journal at
`$Z2M_BACKUP_ROOT/migration-state` (or `Z2M_MIGRATION_JOURNAL`) before and
after every mutating step. A lock directory prevents two migrations; a lock
whose PID is dead or whose boot id differs is treated as stale.

If `apply` is killed between Node removal and Rust verification, run after the
reboot:

```sh
export Z2M_BACKUP_ROOT=/mnt/usb/z2m-migration
sh /root/z2m-migrate.sh recover
```

`recover` reads the journal, stops/disables Rust, removes a partially installed
Rust package if present, waits for the serial port, restores the pre-migration
data, reinstalls the exact Node ipk set from the confirmed backup, starts Node
and requires a fresh `bridge/state=online`. It marks the journal
`rollback_complete`. It never starts two bridges: Rust is stopped and removed
before Node is started.

Phases: `prepared`, `node_stopping`, `node_removing`, `node_removed`,
`rust_installing`, `rust_installed`, `rust_starting`, `verifying`, `complete`,
`rollback_starting`, `rollback_complete`, `failed_manual`, `aborted`.

## 2b. Rollback triggers

Automatic (migration script or operator immediately):

- Rust service does not start or exits repeatedly;
- `bridge/state` is not online within 60 s;
- the serial port is not owned by Rust, or Node reappears;
- `configuration.yaml`/`database.db`/PAN/channel hashes differ from baseline;
- coordinator does not resume the existing network (`bridge/info` network
  identity mismatch);
- RSS exceeds the 96 MiB observation ceiling or the process restarts in a loop.

Manual (operator decision, same rollback):

- paired devices disappear or stop reporting;
- SZ-T04 or Lytko reports are missing/wrong for a sustained window;
- MQTT/HA topics or discovery diverge;
- converter errors repeat for a paired definition;
- telemetry overhead or log growth becomes unacceptable.

Every rollback path stops Rust, waits for the port, starts Node, verifies Node
owns the port and `bridge/state=online`, and never runs commissioning or NV
restore. See `z2m-migrate.sh rollback`.

### 2c. Isolated rehearsal

`packaging/migration/rehearse.sh` runs the real script against a temporary
OpenWrt-style root with fake `opkg`, `df`, `fuser`, `mosquitto_sub`,
`mosquitto_pub` and init scripts. It models overlay free space from package
`Installed-Size`; the initial state has Node installed and Rust absent.

| Scenario | Result |
|---|---|
| successful apply | Node packages removed, 62,400 KiB freed, Rust installed, fresh online accepted |
| Rust install failure | automatic rollback reinstalled all 5 Node ipks and started Node with fresh online |
| only stale retained online | rejected; timeout; automatic rollback succeeded |
| insufficient projected space | refused before Node stopped; no rollback attempted |
| incomplete Node ipk set | rejected before stopping Node |
| SIGKILL after Node removal, then fake reboot | `recover` reinstalled the exact Node set, removed Rust, started Node, fresh online, journal `rollback_complete` |

Run: `packaging/migration/rehearse.sh`.

## 3. Preflight evidence

Record before the window:

- `cat /etc/openwrt_release`, `uname -a`;
- exact Rust ipk name and `sha256sum`;
- `opkg list-installed` output (in the backup);
- `df -k /`, `df -k "$Z2M_BACKUP_ROOT"`;
- `bridge/info` from Node (coordinator, PAN/channel) for comparison;
- serial port owner (`fuser <port>`), Node service status;
- `bridge/state` online and no active interview.

Stop if a second process owns the USB port or the backup checksum fails.

## 4. Migration window

Only after approval:

```sh
export MIGRATION_APPROVED=1
export Z2M_BACKUP_ROOT=/mnt/usb/z2m-migration
export Z2M_RUST_IPK=/mnt/usb/z2m-migration/rust/zigbee2mqtt-rs.ipk
sh /root/z2m-migrate.sh apply --rust-ipk "$Z2M_RUST_IPK"
```

The script:

1. verifies `CONFIRMED` + `SHA256SUMS`, exact Node ipk versions/SHA-256 and
   re-runs preflight;
2. conservatively projects free space after Node removal and refuses before
   stopping Node if Rust or Node rollback would not fit with the opkg reserve;
3. hashes config/database/PAN/channel and writes the migration journal;
4. stops and disables the Node service with a bounded wait, including TERM/KILL
   for a hung process, and waits for the USB port to be released;
5. removes only the recorded Node package set (`node-zigbee2mqtt`, `node127`,
   `node-bufferutil`, `node-serialport-bindings-cpp`, `node-utf-8-validate`)
   after the confirmed external backup;
6. measures overlay free space after removal, compares it with the Rust ipk
   `Installed-Size` + reserve, and refuses the install on insufficient space;
7. installs the Rust ipk with opkg and enables `zigbee2mqtt-rs` only;
8. starts a fresh MQTT subscription before the Rust service, pings it to prove
   connectivity, and waits for a `bridge/state=online` line **after** that
   baseline; a retained Node value cannot satisfy the check;
9. re-hashes network identity; config/database/PAN/channel must be unchanged
   (`state.json` may change);
10. on any failure after Node is stopped, attempts a real rollback: stop Rust,
   restore the pre-migration data, reinstall the full Node ipk set, start Node
   and require a fresh online state. If that fails, it prints
   `AUTOMATIC ROLLBACK FAILED; manual recovery is required` and never reports
   success.

Rust resumes the existing network; no commissioning is invoked.

## 5. Post-migration verification

- `bridge/state=online`, `bridge/info` coordinator/PAN/channel match the
  baseline.
- Every paired device resolves its definition (`definition_identity` events:
  file/index/model/vendor/whiteLabel).
- SZ-T04 publishes temperature/humidity/battery from reports.
- Lytko `_l1/_l2`, state and get/set work; external converter loaded from the
  verified cache/artifact.
- Exposes and HA discovery are published with the same names/topics.
- `tools/virtual-node/homeassistant-gate.sh --live <retained.txt>` returns
  `MATCH` for the paired Lytko/SZ-T04 devices; `cargo test -p z2m-rs --test
  homeassistant upstream_golden_payloads_match` passes for the committed
  multi-endpoint golden fixture.
- A device publishing state is not accepted as HA parity: the discovery
  payloads and retained topics are checked separately.
- No `StartCommissioning`, `beginRestore`, NV write or network-key write in the
  log.
- Remote telemetry receives `lifecycle`, `definition_identity`, `frame`,
  `decoded`, `publish`, `mqtt_in/out` and `runtime` events.
- `/etc/zigbee2mqtt-rs/diagnostics.env` contains only non-secret paths; keep
  the telemetry token in a root-readable file and do not commit it.
- Restart, reboot, MQTT reconnect and log-server outage do not stop Zigbee.
- Serial watchdog: after 10 minutes without controller events the bridge
  probes the coordinator; three consecutive failed probes exit with code 1 and
  procd respawns the process with a fresh serial open. It never sends
  permit-join, network or NV commands. `Z2M_SERIAL_WATCHDOG_SECS=0` disables
  it; the default is 600 seconds.
- After a reboot the converter cache under `/etc/zigbee2mqtt-rs/state` still
  resolves every paired definition (`definition_identity` without a network
  fetch), and the retained discovery topics are unchanged.

Outgoing device-changing commands (`set`, `configureReporting`, `bind`,
`permit_join`, OTA, factory reset) are approved separately, never by this
migration step.

## 6. Rollback

Rust version rollback:

```sh
opkg install --force-reinstall /mnt/usb/z2m-migration/zigbee2mqtt-rs-<known-good>.ipk
/etc/init.d/zigbee2mqtt-rs restart
```

Full service rollback to Node (temporary, disaster recovery):

```sh
export MIGRATION_APPROVED=1
export Z2M_BACKUP_ROOT=/mnt/usb/z2m-migration
sh /root/z2m-migrate.sh rollback --restore-data
```

The rollback stops/disables Rust, removes the Rust package to free space,
waits for the port, restores the verified data archive, verifies every Node
ipk name/version/SHA-256 from `node-packages.tsv`, installs the full set,
checks free space with the opkg reserve, starts Node and requires a fresh
`bridge/state=online`. It never commissions or restores an NV backup.

Disaster recovery when the router is unbootable:

1. Reinstall OpenWrt on the same slot or boot the spare router.
2. Restore `/etc/zigbee2mqtt` from the last `CONFIRMED` archive.
3. Install the saved Node and Windfront ipks from the external server.
4. Start Node and verify the coordinator resumes the existing network.
5. Only then consider a new Rust attempt.

Keep the last confirmed Node archive and ipk permanently on the external
server; do not rely on GitHub or the log server being reachable during
recovery.

## 7. Resource and failure checks

- RSS/VmSize, JS heap, pending jobs, timers and queue depth are in the periodic
  `runtime` telemetry snapshot and `bridge/health`.
- `ulimit -v 196608` (192 MiB, 2026-12-10) is the service cap; the live bridge
  baseline is ~86 MiB VmSize / 60 MiB RSS and the 2026-12-05…10 sessions climbed
  to 130 MiB at the old 128 MiB cap. The 32 MiB JS heap limit and memory guard
  are documented in `docs/hil-readiness.md`; the leak analysis is in
  `backups/20261205-telemetry/analysis-20261210.md`.
- Telemetry spool is bounded (512 KiB default) and lives on tmpfs; the local
  diagnostics file rotates (3 × 4 MiB) and is never written per frame in
  operational mode.
- A telemetry collector outage increments `telemetry_dropped/failures` and
  never blocks Zigbee.

## 8. Go/No-Go

GO only when all are true:

- backup verified locally and on the external server; restore rehearsal
  recorded;
- Rust ipk SHA-256 matches the published feed;
- overlay has enough free space after Node removal (`preflight` ≥ 8 MiB);
- signed golden/resolver/ZCL/ZDO gates are green;
- telemetry collector reachable from the router and outage behaviour tested;
- Virtual Node replays the recorded SZ-T04/Lytko cases with no unexplained
  functional difference;
- no known blocking defect and a named operator owns rollback.

NO-GO on any checksum mismatch, missing Node ipk, unknown port owner, pending
commissioning, insufficient overlay, or unresolved functional differential.

### 8a. Prepared evidence at the 2026-12-01 rehearsal

| Item | Status |
|---|---|
| Rust CI ipk | `zigbee2mqtt-rs_0.1.0-rc4-r1_aarch64_cortex-a53.ipk`; Actions run [46726417738](https://github.com/PriZZZrak/zigbee2mqtt-rs/actions/runs/46726417738), commit `a03bd97`, tag `v0.1.0-rc4` |
| Rust ipk SHA-256 | `b0d020305b4760bc3ae8b75ad1f01310759690f158088ce5477f210664490089` |
| Source archive SHA-256 | `0f837a2ba7e3d677fd7dd2273e8d0a221decc92f5b4b4ec41eaa5a0a90acfea8` |
| Artifact manifest SHA-256 | `5cd34c1226da5ec8dda6745b9d9b88a71596b664416c622b3b96dd1d28942ced` |
| Artifact index SHA-256 | `49f5186fcaadc9aaa85e725f98d366a3ebd168618775f85e3c823d327cc2c182` |
| Artifact graph SHA-256 | `b66df4a0fd7230458c6e3d17675fb0f4df433a4ff0141de98f997a8b5dcff476` |
| External backup bundle | `backups/production-20261130/` (verified controller copy); `CONFIRMED`, `SHA256SUMS` rechecked |
| Node disaster-recovery ipks | `node127`, `node-zigbee2mqtt`, `node-bufferutil`, `node-serialport-bindings-cpp`, `node-utf-8-validate` with `SHA256SUMS` |
| Node removal/install plan | commands in §4 and `z2m-migrate.sh`; not executed on Routerich |
| Automatic rollback | implemented and rehearsed (install failure, stale state, insufficient space) |
| Manual rollback / disaster recovery | documented; full Node ipk set restored in rehearsal |
| Log server parameters | §2 |
| Virtual Node positive/negative | `MATCH` / intentional `DIFF` at `result.temperature` |
| Routerich diagnostics measurement | offline mock traffic, not HIL; see `hil/2026-11-30-diagnostics-overhead.md` |
| Real Zigbee-network HIL | **not run**; requires separate approval |
| Signed CI ipk | **GO**: tag `v0.1.0-rc4` at `a03bd97` produced GitHub Actions feed `0.1.0-rc4-r1`; `Packages.sig` key `70a94d533b5a96a5` |

The local ipk was built with `packaging/opkg/build-ipk.sh` because this
workspace has no `make`/SDK build host; it is verified structurally and by
payload hash, but it is **not** the signed CI feed artifact. A signed feed build
from the same commit is still required before production installation.

Current verdict: **NO-GO for production cutover now**, because the full bridge
has not been run on the live Zigbee network and the Routerich measurement is
mock traffic rather than the full bridge. The CI ipk, source archive, backup,
rollback rehearsal and crash/reboot recovery are ready.
