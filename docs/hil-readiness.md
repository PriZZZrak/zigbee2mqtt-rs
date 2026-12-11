# HIL readiness and results — real converter transport

Status: **HIL executed and production cut over.** This document started as the
readiness report before the first hardware window; the dated sections below
record the 2026-11-27/28/29 HIL runs, the 2026-12-02 production migration and
the 2026-12-06 live converter acceptance. Current status is in the
[documentation index](README.md) and the [0.1.2 release plan](release-plan-0.1.2.md).

## 1. Build under test (readiness build, 2026-11-26)

| Item | Value |
|---|---|
| Target | `aarch64-unknown-linux-musl`, Routerich AX3000 v1, OpenWrt 24.10.8 |
| Binary | `target/aarch64-unknown-linux-musl/release/z2m-rs` |
| Binary sha256 (unstripped) | `ba8e89df698a2f94981019668cb30a227c9ea880f956c7a3324bd92f3fde4c61` |
| Stripped binary | 16,684,808 B, sha256 `ebb4b57959b5576004f5ffce34a2edf4bb27e0143788a9272d523af9b61102c4` |
| Artifact manifest sha256 | `5cd34c1226da5ec8dda6745b9d9b88a71596b664416c622b3b96dd1d28942ced` |
| Index sha256 (`index.z2idx1`) | `49f5186fcaadc9aaa85e725f98d366a3ebd168618775f85e3c823d327cc2c182` |
| Git commit | the commit that adds this report (`git log -- docs/hil-readiness.md`) |

Pure Rust: no C/asm crypto, `rumqttc` with `use-rustls-no-provider` and the
RustCrypto provider; aarch64 musl static build.

## 2. Automatic tests (all green)

| Area | Result |
|---|---|
| Golden runtime corpus | **36 / 36**, 0 unexpected host-call differences |
| Resolver differential | **0 / 11,562** (JSON and `z2idx1`) |
| ZCL corpus | **415 / 415** (2 duplicate-ID buffers asserted as errors on both sides) |
| ZCL frame options/custom cluster | **10 / 10** |
| ZDO frames | **28 / 28** requests+responses (bind/unbind unicast/multicast, address/descriptor/table requests, status/error) |
| Converter release flow | generator twice (determinism), `manifest_verify`, graph/split/asset gates, resolver 0/11,562, ZCL/ZDO, golden 36/36; real Actions run 46012408128 published and 413 assets verified |
| Real Release fetch | direct `tuya-1.js` hash `055da527…` and `ModuleCache` activation from the published Release (2 ignored tests, run manually) |
| Cache manager | 15 tests (generations, fsync/prune order, LKG, budgets, crash, cancellation) |
| Lazy loader | 8 tests (real nous/IKEA/Tuya, offline restart, runtime generations) |
| Dry-run transport | 5 tests (oracle frames, cached reads, custom cluster, concurrency, strict option validation) |
| Real Endpoint transport (mock adapter) | 3 tests (send via adapter, read payload, no mock fallback, bind/unbind ZDO, status errors) |
| Lifecycle | 3 tests (JS fromZigbee/toZigbee/onEvent, exposes == pinned upstream, static vs dynamic exposes cache, timeout+recovery, restart, leave) |
| Pairing lifecycle | 1 test (existing devices first, bounded queue, 120 reports during pairing) |
| HTTPS fetcher | 5 local TLS tests + public mirror + real public GitHub Release asset (CDN redirect) |
| Bridge/extension suite | 9 converter bridge tests + 12 lib tests |

## 2a. Deployment readiness

- `deploy/build.sh <artifact> <out>` builds the aarch64-musl binary, refuses to
  ship it unstripped, stages the binary, manifest, index, shared JS tree and the
  pinned `zigbee-herdsman` JS (no maps/types) and records sha256. The staged
  payload is 16,684,808 B (binary) + 3.7 MB artifact (42 files, no device
  catalog) + 3.6 MB herdsman JS.
- Without `--with-devices` the payload has **no device catalog**; new pairing
  requires `Z2M_CONVERTER_FETCH=https` (trusted manifest retrieval) or a
  separately staged module directory. With `--with-devices`, `dist/devices` is
  the offline module source.
- `procd` service: exclusive serial-port ownership, respawn, nofile limit and
  `ulimit -v 196608` (192 MB address space, raised on 2026-12-10); RSS is
  monitored during HIL. The earlier 128 MB cap was below the observed live
  bridge baseline plus growth; see the telemetry analysis in
  `backups/20261205-telemetry/analysis-20261210.md`.
- Cache/runtime generations keep `active.json` + `lkg.json`; rollback is a
  pointer copy (or artifact-directory restore) and a restart, see
  `deploy/openwrt/README.md`.
- The payload is **staged only**; the live overlay, the Node.js service and the
  Dongle-P were not touched.

## 2b. GitHub Releases distribution

> Historical section: it records the first published converter artifact
> (`converter-vz2hc-26.125.0-zh-11.2.0-abi1`). The current pin is
> `converter-vz2hc-26.139.0-zh-11.3.0-abi1` (426 assets, 421 modules); see
> [converter artifact generator](converter-artifact-generator.md).

- Trusted store: `https://github.com/PriZZZrak/zigbee2mqtt-rs/releases/download/converter-vz2hc-26.125.0-zh-11.2.0-abi1/`.
- Release assets: `manifest.json`, `index.z2idx1`, `index.json`, `graph.json` and
  **408 flat module files** (e.g. `tuya-1.js`), 412 assets total (< 1000 cap).
  Example: `.../converter-vz2hc-26.125.0-zh-11.2.0-abi1/tuya-1.js`.
- The manifest `modules.retrieval` base is the same release URL; each module
  carries a flat `asset` name. The loader downloads only the selected closure,
  never a full archive.
- GitHub redirects to `release-assets.githubusercontent.com` /
  `objects.githubusercontent.com`; the fetcher allows only those hosts when the
  base is `github.com`, rejects HTTP/downgrade, arbitrary hosts and fragments,
  and keeps the redirect/time/size limits. Signed CDN query strings are allowed
  on redirects only.
- **Publication verified.** Actions run
  `https://github.com/PriZZZrak/zigbee2mqtt-rs/actions/runs/46012408128`
  succeeded (3m30s) and published the release. All 413 assets were downloaded
  and verified (`verify-release.js`): manifest `5cd34c12…`, index
  `49f5186f…`, `tuya-1.js` `055da527…`; `SHA256SUMS` matches.
- The fetcher fetched the published `tuya-1.js` both directly and through
  `ModuleCache` (size/SHA-256 verified before activation); the real
  `cli/cli` public asset test and the local TLS redirect suite also pass.

## 2c. SDK package and modes

- `packaging/openwrt-pkg/build.sh` copies the tracked package definition into
  the existing SDK, stages the stripped binary, manifest, index, shared JS and
  herdsman JS, and runs `make package/zigbee2mqtt-rs/compile`. The same staging
  helpers are used by `deploy/build.sh`; there is no second packaging pipeline.
- Package contents: binary (16.68 MB), artifact (3.7 MB, 41 files, **no device
  catalog**), herdsman JS (3.6 MB), init script, mode file. Installed footprint
  ≈ **24.1 MB** plus cache/runtime state (~0.5–1 MB).
- `mode` file selects the explicit configuration:
  `on-demand` → `FETCH=https`, `ALLOW_NETWORK=1`; `offline` → `FETCH=file`,
  `ALLOW_NETWORK=0` with a pre-seeded cache or a `--with-devices` package
  variant. Missing definitions are reported per device/module, never silently
  degraded.
- **SDK build verified in CI.** Actions run
  `https://github.com/PriZZZrak/zigbee2mqtt-rs/actions/runs/46016877970`
  succeeded (5m10s). The published ipk
  `feed/zigbee2mqtt-rs_0.0.1-hil1-r1_aarch64_cortex-a53.ipk`
  (sha256 `33f7abb87c76a923b71e8d4bbc715af8dc4db7c25bf57c7b6811198d64900648`,
  8,315,124 B, Installed-Size 23,818,240 B, `Depends: libc`,
  `aarch64_cortex-a53`) was downloaded and inspected: aarch64 ELF, manifest
  and index byte-identical to the Release, 41 artifact files, shared
  `dist/lib` + `dist/converters`, no `dist/devices`, init/mode present.

## 2d. Routerich memory

Measured with the lazy probe (same quickjs runtime, 20 paired devices, one
module cached; `/tmp` tmpfs):

| Mode | VmPeak | VmSize | VmRSS (peak) | Threads |
|---|---:|---:|---:|---:|
| 20 devices startup | 46.4–46.7 MB | ≈46.7 MB | 26.7–27.3 MB | 7–8 |
| pairing impact | 52.9 MB | 48.4 MB | 33.2 MB | 7 |

The 2026-12-05…10 telemetry sessions show that the live bridge is **not** at
the 46–53 MB probe peak: every session starts at 86–88 MB VmSize, climbs to
130–131 MB, and is respawned by procd at the old 128 MiB cap. RSS is 60→90 MB,
while the JS heap stays ~9.5 MB. The 2026-12-10 rule therefore uses
`ulimit -v 196608` (192 MiB), a 32 MiB JS heap limit and a memory guard that
first restarts the converter worker, then restarts the process gracefully if
memory keeps rising. This is a bounded mitigation for the steady native/heap
growth; the growth itself is still under investigation.

## 3. Live devices (read-only database snapshot)

| Type | IEEE | Manufacturer | Model | Power |
|---|---|---|---|---|
| Coordinator | `0x00124b0024c2d400` | — | Dongle-P | — |
| EndDevice | `0xa4c13887bf43cc0f` | `_TZE200_locansqn` | `TS0601` | Battery |
| Router | `0x404ccafffe5c4ce0` | `LYTKO` | `L101Ze.v2` | Mains |
| Router | `0x1020bafffef50ee8` | `LYTKO` | `L101Ze.v2-TT` | Mains |

Simulated in tests with the real definitions: IKEA `TRADFRI bulb E27 WS opal
1000lm`, Tuya `TS0002`, Aurora `1GBatteryDimmer50AU`, external Lytko
`L101Ze.v2`.

## 4. Allowed operations for the HIL window

Safe (read-only / health):

- `bridge/info`, `bridge/devices`, `bridge/health_check`, `bridge/state`;
- `bridge/networkmap` (ZDO LQI/routing/binding-table reads);
- attribute reads on `genBasic`, `genPowerCfg`, `genIdentify`, `genOnOff`,
  `genLevelCtrl` and definition-supported manufacturer clusters;
- `bridge/request/device/interview` only for a device already interviewed (it
  re-reads descriptors).

Requires explicit approval per command:

- `configureReporting` on a live device (writes device reporting state);
- `bind`/`unbind` (writes binding tables; use a dedicated device);
- `set` (`state`, brightness) on a Lytko relay (physically switches the load);
- `permit_join` with a window ≤60 s (pairing);
- `device/rename`, `options`, `device/remove` with leave/block.

Never:

- `StartCommissioning`, backup restore/`beginRestore` (NIB is rewritten);
- OTA flashing;
- long/open permit-join on the live network;
- two services on the Dongle-P serial port at the same time.

## 5. Backups and rollback

Before the window:

1. Copy the Node.js data directory (`/etc/zigbee2mqtt`: `configuration.yaml`,
   `database.db`, `state.json`, `coordinator_backup.json` if present) and record
   sha256 of every file.
2. Save the staged artifact (`manifest.json`, `index.z2idx1`, `dist/`), its
   manifest sha, and the stripped binary sha.
3. Keep the existing Node.js binary/init and the previous Rust binary.
4. Coordinator backup: capture via the existing Node.js backup path or the
   agreed tool; store off-device and verify it opens.

Rollback conditions:

- coordinator does not resume the existing network;
- a device disappears or reports errors after the switch;
- MQTT/HA state diverges or reports are lost;
- the process exceeds the memory limit or restarts repeatedly.

Rollback steps:

1. Stop the Rust service; verify `/dev/ttyACM0` (or the configured port) has no
   holder.
2. Cache/runtime: copy `lkg.json` over `active.json` (or restore the previous
   artifact directory and clear the cache).
3. Restore the Node.js data directory from the verified copy if it was touched.
4. Start the Node.js service; verify `bridge/state=online`, device count and
   one report.
5. Restore the coordinator backup only if the NIB is damaged (not expected from
   the operations above).

## 6. Known limits

- The real transport has not transmitted to a physical coordinator. Its send
  path is the existing `Endpoint`/adapter code, exercised end-to-end against a
  recording `ControllerAdapter`; hardware evidence is the HIL itself.
- No artifact mirror exists; `HttpsFetcher` is validated against public mirrors
  and a local TLS server, not the future artifact host.
- Routerich overlay has ~568 KB free; the payload must be installed only after
  the agreed migration (external storage or Node removal).
- PERF-001 (≤0.94 s single-report stall during manual pairing) remains a
  low-priority debt.

## 7. HIL run 2026-11-27 (Rust bridge, temporary Node.js removal)

Window: 2026-11-27 19:48–20:24 local (16:48–17:24 UTC), router
`192.168.0.1`, OpenWrt 24.10.8, Dongle-P `/dev/ttyUSB0`. Node.js was stopped,
disabled and removed only after the verified backup in
`backups/node-20261127T150352Z/` (gitignored). The published SDK ipk
`zigbee2mqtt-rs_0.0.1-hil1-r1_aarch64_cortex-a53.ipk`
(sha256 `33f7abb8…0648`) was installed; the bridge ran with the Release
artifact plus the generated `graph.json`, `Z2M_CONVERTER_LAZY=1`, HTTPS fetch
and `ZIGBEE2MQTT_DATA=/tmp/z2m-rust-hil` (copy of `/etc/zigbee2mqtt` with
`advanced.pan_id/ext_pan_id/network_key/channel` filled from
`coordinator_backup.json`).

Passed:

- coordinator resumed the live network (`Started with result 'Resumed'`), no
  `StartCommissioning`, no NIB/NV restore; PAN `0x1A62`, ext PAN
  `0x00124b0024c2d400`, channel 11 unchanged;
- `bridge/state=online`, `bridge/info` version/coordinator/network/permit_join
  correct, `bridge/devices` lists all 4 entries (coordinator + 3 devices);
- lazy converter activation fetched and verified one module from the pinned
  GitHub Release (25,780 B) and created runtime generations;
- Node rollback: 2.14.3-r1 re-installed (node127 22.23.5-r1, forced
  `--force-space` because opkg checks uncompressed Installed-Size against the
  compressed f2fs overlay), `bridge/state=online`, 4 devices, fresh Lytko
  reports and a successful `Датчик температуры/get`
  (`temperature=25.4`, `humidity=33`, `battery=35`).

Failed in this build (fixed and re-verified on 2026-11-28):

- `findDefinition`/`prepare` mismatch: the lazy resolver correctly selected
  the `SZ-T04`/white-label `TH01Z` definition in `devices/nous.js`, but the
  bridge passed only the file (not the definition index) to the JS bootstrap,
  which then selected the first `nous.js` candidate (`D5Z`, a TS0601 energy
  meter) and registered it for the temperature sensor;
- a later prepare attempted `dist/devices/zemismart.js`, which was not part of
  the generation, so `onEvent` failed with `No such file or directory`;
- Lytko devices were reported `Not supported (Router)` because the lazy
  startup did not pass `external_path`; their MQTT state was only the retained
  Node cache;
- the SDK ipk did not contain `graph.json`, so `manifest.verify_package` failed
  at boot and lazy startup disabled itself unless the file was copied by hand.

## 7a. HIL re-run 2026-11-28 (fix verification)

Window: 2026-11-28 08:57–10:06 local (04:57–06:06 UTC), same router and
coordinator. Node.js was removed again after a pre-stop snapshot
(`etc-zigbee2mqtt-hil2-pre.tar.gz`); the ipk was rebuilt locally from the
OpenWrt SDK input tree because this workspace has no `make`, with the same
package layout as CI (outer gzipped tar, `control`/`data` tarballs, root
ownership). Binary sha256 `6f9bea9e…4cdf`, ipk
`zigbee2mqtt-rs_0.0.3-hil3-r1_aarch64_cortex-a53.ipk` sha256
`4eca72eb…6a95`, `graph.json` sha256 `b66df4a0…f476`.

Passed:

- `graph.json` is now part of the package and lazy startup loads without any
  manual copy;
- `Started with result 'Resumed'` on the live network (PAN/ext PAN/key/channel
  unchanged, no commissioning/NV restore);
- all three paired devices resolve:
  - `Датчик температуры` -> `SZ-T04` (`nous.js` #3), not `D5Z`; no `onEvent`
    `zemismart.js` error;
  - `Термостат кухня` -> `L101Ze.v2`;
  - `Термостат спальная/детская` -> `L101Ze.v2-TT` (all five models exported
    by the external converter now resolve; the metadata cache was keyed by
    unset `scenario.model`, so every model had received the first one);
- `bridge/state=online`, `bridge/devices` shows the three definitions above;
- fresh converted reports from both Lytko devices after startup, with the
  external converter's `_l1`/`_l2` fields;
- VmPeak 69 MB / VmRSS 50 MB with the external converter loaded (limit 128 MB
  address space), overlay 36.8 MB free while installed;
- rollback: Node 2.14.3-r1 + node127 22.23.5-r1 re-installed, `bridge/state`
  online, all three devices resolve (sensor `TH01Z`, Lytko variants), fresh
  bedroom report after restart, `/etc/zigbee2mqtt` unchanged against the
  pre-run snapshot.

Known cost of this run: `/root/z2mback` (old 2026-11-06 HIL artifacts, 5.8 MB,
outside the git tree) was kept in `/tmp/z2mback-hold` during the test and was
lost when restoring it to a full overlay; the current Node backup in
`backups/node-20261127T150352Z/` is unaffected.

## 8. GO / NO-GO

**GO for the controlled HIL** (Variant A preferred, Variant B only with the
approved maintenance window), provided the backups above exist and the exact
binary/artifact hashes are recorded in the window log.

**NO-GO for production enablement** until: HIL evidence is captured; the real
transport is validated on hardware; the overlay/procd migration is exercised
on the router; the ZDO corpus is extended if HIL reveals adapter-specific
framing. The converter Release, asset verification, real fetcher download and
SDK-built ipk are now verified (Actions runs 46012408128 and 46016877970).


## 9. Functional converter differential (offline, 2026-11-28)

Fixture: `crates/z2m-rs/tests/fixtures/hil-profile/` (saved HIL database,
three non-coordinator devices) and `node-expectations.json`, generated by
`tools/bench/hil-parity.mjs` from the pinned converters plus the user's
external Lytko file. `crates/z2m-rs/tests/hil_parity.rs` consumes both.

Verified against exact Node oracle output:

- definitions: TS0601 -> `SZ-T04` (`devices/nous.js` #3), kitchen ->
  `L101Ze.v2`, bedroom -> `L101Ze.v2-TT`; model, vendor, exposes and the full
  toZigbee key set (including set/get capability) match;
- fromZigbee: recorded Lytko `hvacThermostat` reports map to
  `local_temperature`/`occupied_heating_setpoint`/`system_mode`/`running_state`
  (including the `_l2` bedroom endpoint) and the SZ-T04 Tuya DP report maps to
  `temperature=25.4`, `humidity=33`, `battery=35`, matching Node;
- set/get: Lytko setpoint -> `write hvacThermostat occupiedHeatingSetpoint=2850`,
  Lytko local temperature -> `read hvacThermostat localTemp`, SZ-T04 report
  interval -> `command manuSpecificTuya dp 17=30`, matching Node host calls;
- configure recording transport: Lytko binds/reads
  `hvacThermostat`/`haElectricalMeasurement`/`seMetering`/`genBinaryInput`;
  SZ-T04 binds `genBasic` and performs the Tuya basic read. No hardware
  operation was issued.

Not yet differential-tested: actual ZCL/ZDO frame bytes and timeout/error
responses for every key; `configureReporting` is not used by these two
definitions; onEvent is present for SZ-T04 but only its recorded execution
path was checked, not compared byte-for-byte with Node.

Memory observation (MEM-001, `docs/evidence/mem-001.md`): the earlier +54 MB over 30k
was traced to QuickJS retaining per-job compiled eval code for the runtime
lifetime. `EvalOptions::transient()` was applied to the per-job source; the
100k + warm 100k replay now plateaus at 52–56 MiB RSS, 29–37 MiB Rust-live and
8.3 MiB JS heap, with zero pending jobs/timers. The ignored regression
`cargo test -p converter-runtime --test memory -- --ignored` guards the
plateau. Scheduler/PERF-001 remain unchanged; HIL-2 still samples RSS/VmSize
and enforces a 96 MiB RSS ceiling.

## 10. HIL-2 checklist and allowed operations

Before an unattended 90-minute window:

1. `hil-runner backup --config ...` creates a new confirmed copy (checksums +
   `CONFIRMED`); the previous copy is never deleted.
2. Preflight free space must be at least 1.5 MiB on the overlay; report/log
   budget is 256 KiB per file with one rotation, so the 3.8 MiB overlay is not
   exhausted.
3. `hil-runner install-hook --config ...` then `check-hook` must pass; the Rust
   HIL service must not be enabled at boot. `check-hook` is offline-verified in
   the runner test suite.
4. Start with `hil-runner start` (detached), not a bare SSH foreground
   command. `status`, `stop`, `collect` are available; `run` still requires
   `HIL_APPROVED=1`.
5. Pass criteria are limited to the target sensor `sensor_ieee`
   (`SZ-T04`/`TH01Z`): a raw ZCL report must be decoded and published with
   `losses == 0`. Without raw capture the best verdict is `LIMITED`; retained
   Node values and foreign devices never count.
6. The sensor is never polled and its reporting interval is never changed.
   If no ZCL report arrives in the window the verdict is `INCONCLUSIVE`.

Allowed in HIL-2 after approval:

- coordinator resume, passive MQTT/ZCL observation, evidence collection,
  start/stop/rollback of the Rust service;
- one safe `get` per device only if separately approved (not needed for the
  SZ-T04 slow-report goal);
- none of: reporting-interval changes, device writes, `permit_join`, channel/
  PAN/NV changes, `StartCommissioning`, restore, OTA, scheduler changes.

## 11. GO / NO-GO (HIL-2)

- **GO for a passive, attended first HIL-2**: offline differential, MEM-001
  plateau and runner tests pass; backup/checksum, hook check and low-space
  guards are in place. Follow `docs/archive/hil-2-checklist.md`.
- **NO-GO for unattended/long HIL** until: the boot hook is installed and
  verified on the router and a raw ZCL capture is confirmed for SZ-T04. The
  observed memory growth is explained and bounded. PERF-001 remains deferred.


## 12. HIL-2 result — 2026-11-29

Attended run, staged payload in `/tmp` (no ipk install, Node packages kept),
hook installed/checked and removed afterwards. Bridge binary sha256
`13814b4d…f6ac`, runner sha256 `48061081…2244`, live data backup
`46a92491…27e7` (confirmed copy). Coordinator resumed (`Resumed`), all three
definitions resolved (`SZ-T04`, `L101Ze.v2`, `L101Ze.v2-TT`).

- verdict: **PASS**, duration 299 s (early finish after confirmation)
- target sensor raw reports: 2 (temperature DP 24.7 °C, humidity DP 32 %),
  bridge publish evidence 2, fresh MQTT sensor publications 2, decoded 2,
  `losses=0`, `data_quality=full`
- retained ignored: 7; live startup-cache publications ignored: 14; internal
  drops: 0
- first temperature/humidity: `2026-11-29T11:56:32.885Z` (15:56:32 local)
- rollback: Node online, coordinator OK, `configuration.yaml` unchanged,
  port owner Node; no Rust process left
- health samples: RSS 47.0–53.1 MiB, VmSize 70.8–74.7 MiB, overlay free
  3.35–3.55 MiB
- evidence: `backups/node-20261129T-hil2/hil2-report.json`, `hil2-report.md`,
  `hil2-events.ndjson`, `hil2-raw-frames.ndjson` (local, gitignored)

The sensor produced a genuine measurement report about five minutes after
start, so the run did not exhaust the 90-minute window or exercise the
no-report/INCONCLUSIVE hardware path; that path remains synthetic-only. No
device writes, reporting changes, bind/configureReporting or permit-join were
performed. HIL-2 functional GO is based on this verified raw→decoded→MQTT
path; a 60-minute-quiet sensor sample is not proven by this run.

## 10. Serial stall recovery (2026-12-03)

At 22:13:20 UTC the router logged:

```text
cp210x ttyUSB0: usb_serial_generic_read_bulk_callback - urb stopped: -32
```

The bridge stayed alive with MQTT online and telemetry flowing, but no Zigbee
frames arrived for 39 minutes. A service restart at 22:54 UTC reopened
`/dev/ttyUSB0`; Lytko and SZ-T04 reports resumed within seconds. No USB
disconnect/reconnect appeared in `dmesg`, so this was a driver/read-URB stall,
not a Zigbee network loss.

`main.rs` now runs a serial watchdog: after `Z2M_SERIAL_WATCHDOG_SECS`
(default 600, `0` disables) without controller events it sends a coordinator
version probe. A successful probe refreshes the timer; three consecutive
failures exit with code 1, and procd respawns the process with a fresh serial
open. The watchdog never sends permit-join, network or NV commands.
