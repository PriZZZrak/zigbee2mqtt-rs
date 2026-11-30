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
- Verified Node ipk for disaster recovery, copied to the external server.
- `mosquitto_sub` available on the router for `bridge/state` checks.
- No pending commissioning, OTA, bind/unbind or reporting change. This plan
  never runs `StartCommissioning`, `beginRestore` or writes NV/PAN/channel/
  network keys.

## 2. External backup (before touching services)

Run on the router:

```sh
export Z2M_BACKUP_ROOT=/mnt/usb/z2m-migration
export Z2M_RUST_IPK=/mnt/usb/z2m-migration/zigbee2mqtt-rs.ipk
export Z2M_NODE_IPK=/mnt/usb/z2m-migration/zigbee2mqtt-node.ipk   # optional but required for DR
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

Do not delete or overwrite the last confirmed backup. Rehearse restore on a
spare router or in a VM before the window if possible.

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
4. installs the Rust ipk with opkg and enables `zigbee2mqtt-rs` only;
5. waits until the Rust process owns the port and `bridge/state=online`;
6. re-hashes network identity; config/database/PAN/channel must be unchanged
   (`state.json` may change);
7. aborts and reports if Node reappears or identity changed.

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
