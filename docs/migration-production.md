# Production migration: Node.js Zigbee2MQTT → zigbee2mqtt-rs

Status: **prepared, not executed.** Every mutating step requires a separate
explicit approval (`MIGRATION_APPROVED=1`) and a maintenance window. The
script refuses to run without it.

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
- `node.ipk` / `rust.ipk` when supplied;
- `opkg-installed.txt` and `opkg-available.txt`;
- `network-identity.txt` — hashes plus PAN/channel; never the network key;
- `SHA256SUMS` and `CONFIRMED` only after `sha256sum -c` passes.

Copy the whole directory to the external server and verify it there:

```sh
sha256sum -c SHA256SUMS
test -f CONFIRMED
```

The prepared offline bundle is `backups/production-20261130/` (gitignored)
with `MANIFEST.md`, `SHA256SUMS`, `CONFIRMED`, the live data archive, the Node
application archive, all five installed Node ipks and the Rust candidate ipk.
Do not delete or overwrite the last confirmed backup.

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

## 2a. Rollback triggers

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

### 2b. Isolated rehearsal

`packaging/migration/rehearse.sh` runs the real script against a temporary
OpenWrt-style root with fake `opkg`, `df`, `fuser`, `mosquitto_sub`,
`mosquitto_pub` and init scripts. It models overlay free space from package
`Installed-Size` and never touches Routerich.

| Scenario | Result |
|---|---|
| successful apply | Node packages removed, 62,400 KiB freed, Rust installed, fresh online accepted |
| Rust install failure | automatic rollback reinstalled all 5 Node ipks and started Node with fresh online |
| only stale retained online | rejected; timeout; automatic rollback succeeded |
| insufficient space after removal | install refused; rollback also failed for space and script printed `AUTOMATIC ROLLBACK FAILED; manual recovery is required` |
| incomplete Node ipk set | rejected before stopping Node |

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
export Z2M_RUST_IPK=/mnt/usb/z2m-migration/zigbee2mqtt-rs.ipk
sh /root/z2m-migrate.sh apply --rust-ipk "$Z2M_RUST_IPK"
```

The script:

1. verifies `CONFIRMED` + `SHA256SUMS` and re-runs preflight;
2. hashes config/database/PAN/channel;
3. stops and disables the Node service, waits for the USB port to be released;
4. removes only the recorded Node package set (`node-zigbee2mqtt`, `node127`,
   `node-bufferutil`, `node-serialport-bindings-cpp`, `node-utf-8-validate`)
   after the confirmed external backup;
5. measures overlay free space after removal, compares it with the Rust ipk
   `Installed-Size` + reserve, and refuses the install on insufficient space;
6. installs the Rust ipk with opkg and enables `zigbee2mqtt-rs` only;
7. starts a fresh MQTT subscription before the Rust service, pings it to prove
   connectivity, and waits for a `bridge/state=online` line **after** that
   baseline; a retained Node value cannot satisfy the check;
8. re-hashes network identity; config/database/PAN/channel must be unchanged
   (`state.json` may change);
9. on any failure after Node is stopped, attempts a real rollback: stop Rust,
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
- No `StartCommissioning`, `beginRestore`, NV write or network-key write in the
  log.
- Remote telemetry receives `lifecycle`, `definition_identity`, `frame`,
  `decoded`, `publish`, `mqtt_in/out` and `runtime` events.
- `/etc/zigbee2mqtt-rs/diagnostics.env` contains only non-secret paths; keep
  the telemetry token in a root-readable file and do not commit it.
- Restart, reboot, MQTT reconnect and log-server outage do not stop Zigbee.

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
sh /root/z2m-migrate.sh rollback --node-ipk /mnt/usb/z2m-migration/node.ipk --restore-data
```

The rollback stops/disables Rust, waits for the port, restores the verified
data archive, reinstalls Node, starts it, and verifies port ownership and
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
- `ulimit -v 131072` (128 MiB) is the service cap; measured Routerich VmPeak is
  46–53 MB and RSS 27–33 MB.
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

### 8a. Prepared evidence (2026-11-30)

| Item | Status |
|---|---|
| Rust candidate ipk | `zigbee2mqtt-rs_0.1.0-dev-20261130_aarch64_cortex-a53.ipk`, 8.1 MB, payload/control/ELF verified |
| Rust ipk SHA-256 | `87569f8e2a9a3f356f4507148f3b1be512982feef27a371840f5a94b71c27345` |
| Stripped binary SHA-256 | `e598f84e7c7d7b1a1214fe0b3bf2a469c4ca377da5a0ba4f375ef64d0667b3f2` |
| Artifact manifest SHA-256 | `29582c64bf46210994032ab2e21882138ae5e5d235c05f974013351910b1837b` |
| External backup bundle | `backups/production-20261130/` and verified copy `/config/z2m-migration-backup-20261130`; `CONFIRMED`, `SHA256SUMS` rechecked |
| Node disaster-recovery ipks | `node127`, `node-zigbee2mqtt`, `node-bufferutil`, `node-serialport-bindings-cpp`, `node-utf-8-validate` with `SHA256SUMS` |
| Node removal/install plan | commands in §4 and `z2m-migrate.sh`; not executed on Routerich |
| Automatic rollback | implemented and rehearsed (install failure, stale state, insufficient space) |
| Manual rollback / disaster recovery | documented; full Node ipk set restored in rehearsal |
| Log server parameters | §2 |
| Virtual Node positive/negative | `MATCH` / intentional `DIFF` at `result.temperature` |
| Routerich diagnostics measurement | offline mock traffic, not HIL; see `hil/2026-11-30-diagnostics-overhead.md` |
| Real Zigbee-network HIL | **not run**; requires separate approval |
| Signed CI ipk | **pending**: no package workflow run exists for the current commit and this workspace has no GitHub write token; local verified ipk is the fallback |

The local ipk was built with `packaging/opkg/build-ipk.sh` because this
workspace has no `make`/SDK build host; it is verified structurally and by
payload hash, but it is **not** the signed CI feed artifact. A signed feed build
from the same commit is still required before production installation.

Current verdict: **NO-GO for production cutover now**, because the signed CI
ipk has not been produced for the current commit, the full bridge has not been
run on the live Zigbee network, and the Routerich measurement is mock traffic
rather than the full bridge. Offline migration preparation and the isolated
rehearsal are complete.
