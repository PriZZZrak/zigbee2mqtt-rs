# Release plan — 0.1.1 (2026-12-10)

> **Historical / superseded.** Completed release plan. 0.1.1 was deployed on 2026-12-10; current production runs the 0.1.2-rc1 validation build. See the [0.1.2 release plan](../release-plan-0.1.2.md).

Status: **0.1.1 released and deployed to production on 2026-12-10**; telemetry
watch continues after the alignment restart.

## Candidate identity

| Item | Value |
|---|---|
| Bridge package (production) | `0.1.1-r1` (aligned 2026-12-10 23:10 UTC+4) |
| Code commit (embedded in production) | `876eac3` |
| Release commit | `876eac3` (0.1.1 version bump and feed pruning on top of the tested candidate `c6034d6`) |
| Docs/status commits | `49851ba`, `6ba271e` |
| Source tag | `v0.1.1` (created 2026-12-10) |
| CI package version (tag-driven) | `0.1.1-r1` (Makefile `PKG_RELEASE=1`) |
| Bridge `bridge/info.version` | `0.1.1` (`CARGO_PKG_VERSION`) |
| Production ipk sha256 | `ba130b8fee21a482e164c84de5a6963fc7b807293973330175c8fb1443186e78` |
| Binary sha256 | `c5bdb5ee3c0ecd29d87444e8b67ad2ecae55448e6cbecc3622c393eac60ba766` |
| Init sha256 | `c7fc7f4ec181ca17c0f1e2206b3f7c011b0c3356603440ed36c13dffe3931fd2` |
| Converter pin | `converter-vz2hc-26.125.0-zh-11.2.0-abi1` |
| Windfront pin | `2.15.1` (separate package, unchanged) |
| Rust target | `aarch64-unknown-linux-musl`, `aarch64_cortex-a53` |

The production package was built locally from commit `09659e3` and the live
Routerich artifact; the public CI package will be built from the release tag and
will carry the `-r1` package release suffix. Both contain the same Rust code.
The decision below chooses whether to install the CI `-r1` package so production
matches the published artifact exactly.

## Version policy (2026-12-10)

Operator decision: this change set is published as **`0.1.1`**, a normal
semantic release rather than another `rc` suffix. The intermediate tag
`v0.1.0-rc22-r7` and feed entry `0.1.0-rc22-r7-r1` created earlier during this
session are withdrawn: the tag is deleted and the feed entry is removed before
the new signed feed is written. `crates/z2m-rs` now carries version `0.1.1`, so
`bridge/info.version` matches the package instead of reporting `0.1.0`.
Superseded versions are listed in `packaging/opkg/feed-prune.txt` and removed
by the tag workflow before it re-signs `Packages`.

## Scope

Included in this release:

- production test-transcript/spy removal (`Mqtt.attempted`,
  `Logger.console_writes`/`winston_logs`);
- bounded 512-message per-client frontend WebSocket queue;
- 192 MiB service address-space cap and 32 MiB QuickJS heap cap;
- converter-worker / process memory guard with lifecycle telemetry;
- telemetry collector session-count retention and cleaned local telemetry;
- release version bump to `0.1.1` (also reported by `bridge/info.version`);
- feed pruning of superseded versions before signing;
- docs/status updates for the 2026-12-10 deployment.

Not included / not claimed:

- no new HIL. The last hardware P0 acceptance remains 2026-12-06 on
  `0.1.0-rc22-r6`; this release has production smoke and telemetry evidence only.
- no OTA change; production OTA remains disabled/outside scope.
- no change to Zigbee NV, PAN, channel or keys.
- no external-extension/ESM support expansion.
- no Windfront or converter-artifact change.

## Repository audit (2026-12-10)

| Area | Result | Notes |
|---|---|---|
| Worktree | clean | no uncommitted tracked changes; local evidence under `backups/` is ignored |
| Code hygiene | pass | no `todo!()`/`unimplemented!()` in `crates/`; `git diff --check` clean |
| Targeted tests | pass | converter-runtime, z2m lib, controller, frontend; details below |
| Test isolation | fixed for TLS tests | `https_fetcher` used pid+timestamp temp dirs; parallel tests could collide and present one cert while trusting another (`BadSignature`). Now pid+atomic counter (7/7). Other test binaries still use pid+timestamp paths; no failure observed there, follow-up note under open risks |
| Timing margins | fixed | consecutive gate runs exposed three timing flakes, each fixed on the test side: `https_fetcher` temp-dir collision (`4a41c23`), `bind` waited 1200 ms for a 1000 ms debounced poll (`2c538f8`), and `receive` emitted messages 60 ms apart so a slow database write collapsed the `elapsed` timestamps (`54273e2`). `receive` is now 10/10 and `bind` 10/10. The same commit waits for the three automatic `configure` attempts before asserting the count. A fourth gate run hit `lazy_dispatch` tests sharing the process-wide injected database under parallel threads (CI already runs that target with `--test-threads=1`); those tests now take the `serial()` guard (`36e8d64`, 10/10 at 8 threads and 4/4 at 1). Serialized runs also exposed `logger_timestamp` pinning `TZ=UTC` after libc had cached the zone; it now calls `tzset` (`c6034d6`). No product behavior changed |
| Full `cargo test --workspace` | **pass** | `RUST_TEST_THREADS=1 CONVERTER_ARTIFACT_DIR=... cargo test --workspace` completed every target and the workspace doc-tests with no failure. Earlier runs exposed one product-side converter bug and five test-harness flakes, all fixed: wrong-artifact `CONVERTER_ARTIFACT_DIR`, `converter_bridge` prepare/timeout (`68c1c15`, `eac0ad1`), TLS temp-dir collision (`4a41c23`), debounced poll margin (`2c538f8`), `elapsed`/configure timing (`54273e2`), lazy-dispatch shared database (`36e8d64`), cached timezone (`c6034d6`) |
| Clippy | pass for changed crates | `-p z2m-rs -p converter-runtime --all-targets`: no errors, pre-existing test warnings only; full workspace re-run in gate |
| Formatting | **pre-existing drift** | `cargo fmt --check` reports unrelated old files; do not run a global fmt in this release (avoids churn); changed files are formatted manually |
| README sync | pass | `tools/docs/check-readmes.py 09659e3` passed; both READMEs updated together |
| Shell/Python syntax | pass | package/deploy scripts `sh -n`; telemetry server `py_compile` |
| Secrets | pass | tracked TLS files are test fixtures under `crates/z2m-rs/tests/fixtures`; no production credentials found |
| Converter pin | pass | live artifact `artifactId` matches `packaging/converter-release.json` |
| Windfront pin | pass | `packaging/windfront.version` = `2.15.1`; separate package |
| Packaging cap | pass | package init and deploy init use `ulimit -v 196608`; installed process reports `Max address space 201326592` |
| CI release path | conditional | `v*` tag triggers `.github/workflows/z2m-rs-package.yml`; it builds a signed feed and source archive but **does not run the full test suite**, so the local gate is mandatory |
| GitHub Release assets | manual | workflow publishes feed/source but does not create a GitHub Release; create it explicitly after CI |
| Docs consistency | fixed | stale "migration prepared, not executed" in `docs/openwrt-packaging.md` corrected; historical 128 MiB HIL notes are retained as history |

### Tests already run

- `cargo test -p converter-runtime` — pass (23 + other runtime tests).
- `cargo test -p z2m-rs --lib` — 38 pass.
- `cargo test -p z2m-rs --test controller` — 4 pass, including the production
  spy-disabled regression.
- `cargo test -p z2m-rs --test frontend` — 12 pass (WS replay/broadcast/TLS).
- `cargo clippy -p z2m-rs -p converter-runtime --all-targets` — no errors.
- `cargo clippy --workspace --all-targets` — no errors, pre-existing warning
  classes only (test `serial()` guards are intentionally held across awaits).
- `RUST_TEST_THREADS=1 CONVERTER_ARTIFACT_DIR=... cargo test --workspace` — pass
  on 2026-12-10; includes `external_converters`, `external_mqtt`,
  `external_precedence` and `lazy_dispatch`, so the CI-style external suite
  also ran inside it.

## Telemetry gate — 2 h (2026-12-10 16:17 UTC+4)

**PASS** for the memory objective at 2 h:

- PID 30570 still running; `bridge/state=online`; 5 devices + coordinator;
  live Lytko reports (`last_seen` is current in the telemetry stream).
- VmSize 66.3 → **89.2 MB**, RSS 43.9 → **63.6 MB**, JS heap ~9.5 MB.
- Growth **+22.9 MB / 2 h** = **0.19 MB/min**, about half the old median
  0.375 MB/min (old sessions restarted every 1–3 h).
- `memory_guard` lifecycle events: **0**; no restarts; no new error logs.
- The 3 h check remains scheduled; the release stays conditional on it.

## Telemetry gate — 3 h (2026-12-10 17:20 UTC+4)

**PASS** for the memory objective at 3 h; same PID/session, no guard events:

- PID 30570 still running; `bridge/state=online`; 5 devices + coordinator;
  live `last_seen` at 13:19:53Z; no new error logs.
- VmSize 66.3 → **94.4 MB**, RSS 43.9 → **68.0 MB**, JS heap ~9.5 MB.
- Growth **+28.1 MB / 3.1 h** = **0.15 MB/min**, below the 2 h rate
  (0.19 MB/min) and about 40% of the old median (0.375 MB/min).
- `memory_guard` lifecycle events: **0**; same telemetry session; no restarts.
- At this rate the 176 MiB soft threshold is roughly 9 h away and the 192 MiB
  hard cap roughly 11 h away; the old build restarted every 1–3 h.

## Release gates

All must be green before creating the tag:

1. **Telemetry 2 h** (2026-12-10 ~16:16 UTC+4): no restarts, no guard events,
   VmSize/RSS trend safely below soft thresholds, `bridge/state=online`, devices
   and live `last_seen`, no new errors.
2. **Telemetry 3 h** (~17:18 UTC+4): same; compare against the old
   `86.7 → 130.7 MB / 1–3 h` restart curve.
3. **Full workspace tests** with external converter artifact and serial test
   threads (the injected entity database is process-wide, so parallel targets
   race): `RUST_TEST_THREADS=1 CONVERTER_ARTIFACT_DIR=... cargo test --workspace`.
4. **External converter suite** exactly as CI runs it:
   `external_converters` (7), `external_mqtt` (1), `external_precedence` (1),
   `lazy_dispatch --test-threads=1` (4) — **pass** on 2026-12-10.
5. **Full clippy** `--workspace --all-targets`; triage any new warning.
   **Pass with warnings only**: no errors; the tree keeps its pre-existing
   `await_holding_lock`/naming warnings in test code. The new `serial()` guards
   in `lazy_dispatch` add the same `await_holding_lock` warning class that
   `bind`/`receive`/`configure` already carry, because the guarded state is the
   process-wide entity database.
6. **Reproducible aarch64 build** from the release tag; `file` says aarch64
   static; source archive produced with `packaging/openwrt-pkg/source.sh`.
   **Local build pass** (2026-12-10, see below); the source archive is produced
   by the tag workflow from the same commit.
7. **Real IPK payload inspection**: artifact manifest/index/graph, no
   `dist/devices`, licenses/SOURCE, init script, 192 MiB cap.
   **Local payload pass** (manifest/index/graph byte-identical, licenses match,
   init/mode present, aarch64 static ELF); `SOURCE.txt` is CI-only.
8. **Docs**: README/README.ru sync, AGENTS production status, release notes,
   no stale production claims.
9. **CI tag workflow** success: signed `Packages`/`Packages.gz`/`Packages.sig`,
   `*.ipk`, `*.meta`, `*.source.tar.gz`; feed fast-forward only.
10. **Release assets** uploaded and checksums recorded; no overwrite of an
    existing release/tag. **Done**: GitHub Release `v0.1.1` carries the ipk,
    `.meta`, source archive and `SHA256SUMS`; checksum re-verified from the
    download URL.

## Local package verification (2026-12-10)

Final `0.1.1` binary built from the release tree with
`cargo zigbuild --release -p z2m-rs --target aarch64-unknown-linux-musl`:

- `file`: `ELF 64-bit LSB executable, ARM aarch64, statically linked, stripped`.
- Stripped build binary: 17,804,256 bytes,
  sha256 `f8771216b11e5e2b2d64c2611de7ab505ef779720b0f2ae07d3ec9ed8d443ac4`.
- `bridge/info.version` now reports `0.1.1` from `CARGO_PKG_VERSION`.

The SDK packaging path was exercised end to end during the withdrawn rc22
attempt: the ipk built, `control` carried the expected version/architecture,
the artifact `manifest.json`/`index.z2idx1`/`graph.json`, licenses, init script
and `mode` conffile were present, `dist/devices` was absent and the binary was
an aarch64 static ELF. That local ipk used the repository test artifact
(`artifactId` `dev-local`), so it was never publishable.

The final `0.1.1-r1` ipk is built and payload-checked by CI from the tag with a
fresh SDK, the pinned artifact and `SOURCE.txt`; the CI artifact is
authoritative. A redundant local rebuild for `0.1.1` was stopped during the
SDK `prereq` re-hash and is not a release gate.

## Version and tag decision

Operator decision (2026-12-10): publish as `0.1.1`, not another `rc` number.

1. Withdraw the intermediate `v0.1.0-rc22-r7` tag and the
   `0.1.0-rc22-r7-r1` feed entry.
2. Commit the `0.1.1` version bump (`crates/z2m-rs`, package default), the
   superseded-version list and the docs.
3. Tag **`v0.1.1`** and push `main` and the tag. CI builds `0.1.1-r1`, removes
   the superseded feed entry, re-signs `Packages` and publishes the feed.
4. Install the CI `0.1.1-r1` package on Routerich in an authorized window
   (operator approved) so `opkg`, source archive and `bridge/info` agree, then
   re-check state, devices and telemetry.

The package restart does not change Zigbee configuration/data; the existing
rollback bundle remains valid.

## Superseded rc22 attempt (2026-12-10 16:28 UTC)

The first tag in this session, `v0.1.0-rc22-r7` at commit `965ee4d`, ran package
workflow `48593093107` successfully in 7m 34s and published
`0.1.0-rc22-r7-r1` (ipk sha256 `479b28c5…`, source sha256 `b5b335ab…`,
`GIT_COMMIT` `965ee4d`). Payload checks passed, but the operator withdrew the
numbering, so the tag and feed entry are not part of the release. The artifact
hashes remain in the CI log and in `backups/20261210-release-rc22-r7/superseded/`
for audit only.

## Tag and CI — 0.1.1 (2026-12-10 18:48 UTC)

- Annotated tag **`v0.1.1`** pushed at release commit `876eac3` (tag object
  `1a6eb791`); the withdrawn `v0.1.0-rc22-r7` tag was deleted from `origin`.
- Package workflow `zigbee2mqtt-rs package` run `48620470832`: **success**;
  bilingual-README and observability workflows for `main`: **success**; GitHub
  Pages deployment completed.
- Feed: `0.1.1-r1` published; the superseded `0.1.0-rc22-r7-r1` entry and files
  are absent from the re-signed `Packages` (checked via the `gh-pages` branch
  and the public URL once the Pages cache refreshed).
  - ipk 8,804,293 bytes,
    sha256 `a6ee50e2349c507c7c87f6577ac7d0c79d15f3f733bc1a15f3737b44d6397030`;
  - source archive 40,362,570 bytes,
    sha256 `5c0d777cf133d382d14d038b935f3b2ed92598bd8852ed2fa32c546a7aef0782`,
    `GIT_COMMIT` `876eac3`;
  - packaged binary sha256
    `6369ad433efed8397b7ffe6be381d8e150f604ccd07ca1f21976a126f567965a`.
- CI ipk verified against `.meta`/feed: control `0.1.1-r1`,
  aarch64 static ELF, pinned manifest identity
  (`z2hc-26.125.0-zh-11.2.0-abi1`, ABI 1, GitHub Release retrieval),
  byte-identical `index.z2idx1`/`graph.json`, no `dist/devices`, init and
  `mode`/`diagnostics.env` present, `SOURCE.txt` matching the source archive,
  206 vendored crates and no unlicensed fixture, 192 MiB cap.
- Evidence copies: `backups/20261210-release-0.1.1/`; the withdrawn rc22
  artifacts are under `backups/20261210-release-rc22-r7/superseded/`.
- GitHub Release **`v0.1.1`** published:
  <https://github.com/PriZZZrak/zigbee2mqtt-rs/releases/tag/v0.1.1> with the
  ipk (8,804,293 bytes), `.ipk.meta`, source archive (40,362,570 bytes) and
  `SHA256SUMS`; a fresh download of the ipk matches
  `a6ee50e2…`. The release is marked latest and not a prerelease.

## Production alignment (2026-12-10 23:10 UTC+4)

Operator-authorized install of the CI package:

- Uploaded `zigbee2mqtt-rs_0.1.1-r1_aarch64_cortex-a53.ipk`, verified sha256
  `a6ee50e2…` on the router. The rollback `0.1.0-rc22-r7` ipk was already in
  `/tmp` and `backups/20261210-deploy-guard/out/`.
- Stopped the old process (PID 30570), waited for `/dev/ttyUSB0` release, ran
  `opkg install`: exit 0, `0.1.0-rc22-r7` → `0.1.1-r1`. The operator-modified
  `/etc/zigbee2mqtt-rs/diagnostics.env` was kept (opkg wrote
  `.env-opkg`, removed after verification); `configuration.yaml` sha256
  `53a0acde…` unchanged; init script unchanged
  (`c7fc7f4e…`).
- Started the service; PID 7518, `bridge/state=online`,
  `bridge/info` version `0.1.1`, commit `876eac36`, coordinator ZStack3x0,
  5 devices + coordinator interviewed, `Max address space=201326592`.
- Baseline VmSize 65.9 MB / RSS 43.6 MB / heap 5.8 MB; telemetry session
  `z2m-7518-1796929767109`; `memory_guard` events 0. Diagnostics show
  `hvacThermostat`, `haElectricalMeasurement` and Tuya frames decoded, with
  state publishes to both thermostats, the temperature sensor and the two
  unnamed devices.
- Rollback if needed: stop, `opkg install` the rc22-r7 ipk from `/tmp`,
  start; the verified rc22-r6 snapshot remains in
  `backups/20261210-deploy-guard/current/`.

## Release steps

### A. Freeze and final checks

```sh
git status --short                  # must be clean
cargo test --workspace             # with CONVERTER_ARTIFACT_DIR
cargo clippy --workspace --all-targets
python3 tools/docs/check-readmes.py HEAD
```

Stop if telemetry gate fails or any test/CI gate fails.

### B. Release commit and tag

```sh
# add release notes/plan/docs only; no code changes
git add docs/archive/release-plan-0.1.1.md packaging/opkg/feed-prune.txt Cargo.lock \
  crates/z2m-rs/Cargo.toml packaging/openwrt-pkg/zigbee2mqtt-rs/Makefile
git commit -m "release: 0.1.1"
git tag -a v0.1.1 -m "zigbee2mqtt-rs 0.1.1"
git push origin main
git push origin v0.1.1
```

The tag push triggers `z2m-rs-package`; do not force-push or move the tag.

### C. CI verification

- Confirm the workflow checked out the tag and verified the pinned converter
  Release.
- Confirm `0.1.1-r1` ipk, `.meta`, `.source.tar.gz` and signed feed.
- Confirm `0.1.0-rc22-r7-r1` is gone from the re-signed `Packages`.
- Download the CI ipk and source archive; verify SHA-256.
- Inspect the IPK payload as in gate 7.

### D. GitHub Release

Create `v0.1.1` with:

- `zigbee2mqtt-rs_0.1.1-r1_aarch64_cortex-a53.ipk`
- its `.meta` and `.sha256`
- `…source.tar.gz` and `SOURCE.txt`
- release notes (below)
- feed URL / install snippet

Do not attach the withdrawn rc22 package or the local dev-local artifact; only
the CI `0.1.1-r1` ipk, `.meta`, `.sha256`, `SOURCE.txt` and source archive.

### E. Production alignment (authorized)

The operator approved installing the CI package:

1. Verify and back up the current `rc22-r7` binary/init (already in
   `backups/20261210-deploy-guard/current/` and `/tmp`).
2. Stop the service; wait for `/dev/ttyUSB0` release; install the CI
   `0.1.1-r1` package (verify sha256 first); keep live conffiles; start.
3. Verify `bridge/state=online`, `bridge/info.version=0.1.1`,
   `bridge/info.commit` = tag commit, all devices, live `last_seen`,
   `Max address space=201326592`, telemetry session.
4. Record the new evidence under `backups/20261210-deploy-guard/`.
5. Roll back to the local `rc22-r7` (or `rc22-r6`) package if not online within
   5 minutes.

### F. Post-release

- Watch telemetry for 2–3 h after the release/alignment.
- Check guard lifecycle events, VmSize/RSS trend, no restarts, devices/last_seen.
- Verify the signed feed install path on a non-production system if available.
- If the guard fires or the trend regresses, stop the rollout, roll back and
  keep the release notes limited to the observed evidence.

## Release notes (draft)

```markdown
# zigbee2mqtt-rs 0.1.1

Memory/stability maintenance release.

## Changes
- Disabled MQTT/logger test transcripts in production; they retained every
  published payload/log line for the process lifetime.
- Bounded the per-client frontend WebSocket queue (512 messages); a frozen tab
  can no longer grow it without bound.
- Lowered the QuickJS heap cap to 32 MiB and raised the service address-space
  cap to 192 MiB.
- Added a memory guard: converter-worker restart at the soft threshold, graceful
  process restart before the hard cap, with lifecycle telemetry.
- Telemetry collector: session-count retention; cleaned duplicate sessions.
- Converter startup no longer resolves an empty external-converter path, which
  could report a spurious `path is outside the converter sandbox` error on
  installations without external modules.

## Evidence
- Production post-deploy baseline: VmSize 66.3 MB / RSS 43.9 MB (old 86.7/60).
- 192 MiB limit verified; uncompressed Windfront main JS now HTTP 200.
- 2 h: VmSize 66.3 → 89.2 MB, RSS 43.9 → 63.6 MB (+22.9 MB, 0.19 MB/min).
- 3 h: VmSize 94.4 MB, RSS 68.0 MB (+28.1 MB, 0.15 MB/min), JS heap ~9.5 MB.
- Same process/session for 3.1 h, zero memory-guard events, no restarts,
  bridge online, 5 devices + coordinator with live reports.
- No new HIL; last hardware P0 acceptance 2026-12-06 on rc22-r6.

## Known limits
- The steady VmSize growth is mitigated by caps/guard, not fully root-caused.
- OTA remains outside verified scope.
- External extensions and ESM remain unsupported.
```

## Rollback

- Local: `backups/20261210-deploy-guard/current/` has the verified rc22-r6
  binary/init plus config/database/state snapshots; `/tmp` has the same
  binary/init on the router.
- Stop, restore binary/init, start, verify `bridge/state=online`,
  `bridge/info.commit=0ec0e7ce` (or the current `rc22-r7` commit), devices and
  `last_seen`.
- Do not run commissioning/restore or change Zigbee NV/PAN/channel/keys during
  rollback.
- Keep the failed package/logs for analysis.

## Open risks

- 2 h/3 h telemetry is not a substitute for a long soak; the guard is the
  safety net, not proof that the underlying growth is fixed.
- The CI package is `0.1.1-r1`; production is aligned to it in the same
  authorized window after the tag workflow succeeds.
- GitHub Release and the signed feed are published; keep the `0.1.1-r1` feed
  entry and the release assets in sync if either is ever re-uploaded.
- The public feed and GitHub Release are separate actions; the workflow updates
  the feed but does not create the GitHub Release.
- Several other integration tests still build temp paths from pid+timestamp.
  The same nanosecond collision is possible; only `https_fetcher` failed this
  way. Worth a follow-up sweep, not a release blocker.
