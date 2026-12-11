# AGENTS.md — zigbee2mqtt-rs

Read this file before changing the repository. If an unresolved decision in §5
affects the task, ask before implementing that part.

## 1. Current state

- Develop on `main`. Rust on aarch64 OpenWrt is the deployment architecture.
  The bridge embeds `quickjs-oxide` for pinned upstream JS converters. Node.js
  in this architecture runs off-router for offline oracle/replay and build
  tooling only; it is never a sidecar or fallback for Rust.
- Production migration was **executed on 2026-12-02**: Node.js packages and
  `/opt/zigbee2mqtt` are removed and Routerich runs `zigbee2mqtt-rs` only.
  Production currently runs the `0.1.2-rc1` validation build (package
  `0.1.2~rc1-r1`, tag `v0.1.2-rc1`, commit `1be9084`), installed on 2026-12-11
  from the signed feed for a 24 h telemetry gate with the same 192 MiB address
  space cap, 32 MiB JS heap and memory guard. `0.1.1-r1` (commit `876eac3`) is
  the tested rollback baseline; deployment evidence and both packages are
  under `backups/20261211-rc1-deploy/`. The final `0.1.2` product package is
  telemetry-free. The live P0 converter-triggered interview acceptance passed
  on 2026-12-06. The earlier HIL-2 rollback is historical.
  See [HIL readiness](docs/hil-readiness.md) and
  [production migration](docs/migration-production.md).
- R1 (`r1-2026-11-20`) was the core-only milestone. Its JS exclusion describes
  that milestone, not current `main`. The earlier Boa implementation and
  evidence are on branch and tag `archive/boa-js-host-20261106` (commit
  `502601f`). Do not resurrect its per-device interpreter architecture.

## 2. Mission and target

Build a pure-Rust Zigbee-to-MQTT bridge for Routerich AX3000 v1, OpenWrt
24.10.8 (aarch64), and SONOFF Dongle-P (CC2652P / Z-Stack 3.x), preserving
observable upstream Zigbee, MQTT, Home Assistant, Windfront and storage
contracts. Keep Z-Stack 1.2 (CC2530/CC2531) compatibility paths and offline
tests; do not imply hardware acceptance beyond the evidence. Maintain support
for ZNP serial and TCP transports.

## 3. Non-negotiable rules

1. Measure relevant performance on the target before changing architecture.
2. Use one bridge event loop for ordering; expensive work goes to workers
   and returns via channels. Publish responses before expensive follow-up work.
   No process-wide event-loop lock or lock held across `.await`.
3. Bound waits and queues, including coordinator requests, MQTT publishes,
   persistence and JS jobs. Log and defer/fallback on timeout as appropriate.
   Keep JS execution in the bounded worker; no interpreter per device or
   request and no rebuilding the catalog for each session.
4. No stubs, placeholders, `todo!()` or `unimplemented!()` in production
   paths. Use explicit unsupported outcomes. Port observable behavior,
   including wire bytes, formats, ordering, side effects, errors and retries;
   use pinned tests, golden fixtures or transcripts as evidence. Ask before
   changing an observable contract when exact compatibility is infeasible.
5. Treat the packaged manifest and pinned GitHub Release as the converter
   trust root. Verify path, size, hash and ABI as applicable before use; keep
   activation crash-consistent with an available last-known-good generation.
   Offline mode must not fetch from the network. Do not accept arbitrary
   converter sources, bypass verification, or change published assets/hashes.
   External JS is operator opt-in and trusted, limited to the converter host
   API. Do not silently widen JS filesystem, process or network access, or
   reintroduce arbitrary JS extensions.
6. No live SSH/deploy, service restart/stop, install, serial open, device
   command, pairing, or edit to production data/configuration (including
   `ref/configuration.yaml`) without specific operator authorization. Use a
   confirmed, checksummed backup, exclusive serial ownership and a rollback
   plan for any authorized window. Approval for a passive run does not
   authorize outbound device changes, writes, binding/reporting, permit join
   or OTA. Never commit credentials or production configuration.
7. Never change Zigbee NV, PAN, channel or network keys on a live installation.
   Never run `StartCommissioning` or `beginRestore` there: they can delete
   NIB and form a new network. Destructive commissioning and restore tests
   are limited to a PTY/fake ZNP or explicitly dedicated test hardware. Do not
   repeat the destructive 2026-11-10 HIL runs on the live network.

## 4. Supported scope and evidence

- Core: Z-Stack/ZNP, ZDO/ZCL and controller models, MQTT and bridge requests,
  HA discovery, Windfront HTTP/WebSocket API and separately packaged assets,
  compatible config/database/state and OpenWrt service.
- Converter layer: shared host plus the pinned upstream converter catalog,
  fingerprint resolver, lazy loading, verified offline cache and one trusted
  external module. See [artifact documentation](docs/converter-artifact-generator.md).
- Operations: remote diagnostics with bounded, non-blocking delivery, and
  offline Virtual Node differential replay. Protect trace and transport
  credentials; keep live captures outside Git.
- Scope limits: unsupported adapter families, live OTA acceptance without a
  verified device and authorized window, full catalog/HA/Windfront parity,
  CC2531 hardware acceptance and long-run HIL must not be claimed. Published
  packages and offline tests do not establish production readiness.

## 5. Decisions and remaining questions

- Use the observed scope and status in §1 and §4; the R1 Q1–Q6 exclusions and
  coordinator-only acceptance are historical. R1-era source comments that
  reference these decisions describe that porting phase.
- `rumqttc` remains the `rumqttc-v4-next` alias with
  `default-features = false`, `use-rustls-no-provider` and the pure-Rust
  `rustls-rustcrypto` provider for MQTT TLS.
- The Rust port and repository-authored code are GPL-3.0-only. Preserve
  original licenses and notices for upstream materials. Exceptions, including
  separately licensed components and the unlicensed Lytko test input, are
  listed in [third-party notices](THIRD_PARTY_NOTICES.md). Publish matching
  Corresponding Source alongside each new public binary package.
- Production migration and any hardware window require separate explicit
  approval. A maintenance window does not authorize changes to network
  identity or controller NV.

## 6. Technical constraints

- Pure Rust application and JS engine; no C/C++/assembly crypto or native
  application libraries. Verify target dependencies and features with
  `cargo tree -e features` and the lockfile. Keep static
  `aarch64-unknown-linux-musl` and native Linux builds working.
- Keep `src/lib.rs` and a thin `src/main.rs`, wrapper ownership as described in
  [dependency map](docs/dependency-map.md), static cluster handlers and the
  ZNP transport actor with request matching/timeouts.
- Prefer the existing local Node/tsx toolchain in `/config/.local/bin`, if
  installed. See [oracle tooling](tools/oracle/README.md).
- Do not commit user-owned files (`ref/`, `scripts/mqtt_log.sh`, `.opencode/`,
  local backups, etc.) or discard unrelated working-tree changes.

## 7. Upstream and evidence policy

- Pin Zigbee2MQTT, herdsman, converters, Windfront and their applicable
  dependencies. See `packaging/converter-release.json`,
  `.github/ci/package-lock.json` and `packaging/windfront.version`. Keep
  pinned parity and freshness against latest upstream separate.
- Read the pinned source, callers and tests before porting. Record the
  revision in each ported file, upstream names and `file.ts:line` anchors on
  ported symbols, with immutable links where possible. Record license
  provenance and retain upstream notices; behavioral compatibility is not a
  license to copy source.
- Follow [porting and parity](docs/porting-parity.md). Add evidence and tracker
  rows with the implementation. Keep hardware rows pending without hardware
  results; preserve HIL reports, golden corpus and differential fixtures.

## 8. Workflow

1. Read this file and task instructions. Inspect relevant archived evidence
   before redesigning a behavior that was previously tested.
2. Resolve decisions before coding affected areas. Deliver small verifiable
   slices with appropriate tests; for ported functions include applicable
   upstream tests, differential cases or transcripts and parity updates.
3. Run `cargo fmt`, `cargo test`, `cargo clippy` and parity checks for changed
   Rust code. Avoid unrelated formatting churn. Use relevant documentation
   and packaging checks for non-runtime changes.
4. Commit the scoped change and report pins, evidence, tests, and remaining
   limits. Never rewrite published history or force-push `main` without
   explicit approval.

### One task, one commit

Each task MUST end in exactly one commit. Do not mix unrelated tasks in a
commit and do not spread one task across several commits. If a task genuinely
requires a split (for example, a mechanical rename followed by behavior
changes), explain why and get approval before committing.

### Bilingual README synchronization

`README.md` and `README.ru.md` are equally maintained project documentation.

Whenever an agent modifies either README, it MUST review and update BOTH files in the same change.

The two files MUST remain semantically equivalent, including features, limitations, installation steps, commands, links, compatibility claims, licensing and project status.

A change to only one README is incomplete and MUST NOT be committed or submitted.

This rule applies to all future coding agents and documentation updates.

## 9. Acceptance and release claims

Use the recorded R1/HIL evidence for coordinator resume, MQTT/HA bridge
entities, frontend, storage and the tested converter paths. Record hardware,
binary/artifact hashes, exact commands, results and rollback for any new
authorized run. Report migration as completed only after documented production
cutover and post-migration checks. Release and feed publication are separate
from production deployment.

## 10. Repository layout and local state

Keep project-adjacent state inside the repository so a checkout has one
predictable root. Tracked source lives in:

- `crates/` — Rust crates;
- `packaging/` — OpenWrt/opkg/feed packaging;
- `tools/` — oracle, replay, benchmark and artifact tooling;
- `docs/` — design, parity and evidence documentation;
- `deploy/` — service staging helpers;
- `licenses/` and `THIRD_PARTY_NOTICES.md` — licensing;
- `.github/` — CI workflows and locked CI inputs.

Local-only, user-owned or generated trees are gitignored and stay in the
repository:

- `backups/` — router data/logs, confirmed rollback bundles, telemetry
  evidence and other project-adjacent state;
- `ref/` — user-supplied inputs and screenshots (never committed);
- `.upstream/` — pinned upstream source trees;
- `target/`, `openwrt-sdk/`, `openwrt/` — local build/toolchain output.

Rule: **all local backups, router logs, telemetry evidence and other
project-adjacent state MUST live under `backups/<YYYYMMDD>-<purpose>/` inside
this repository.** Do not create sibling project directories such as
`/config/z2m-*`; if an external directory already exists, move its valuable
contents into `backups/` and remove the external directory. Never commit
`backups/` or `ref/`, and never put credentials or production configuration
into tracked files.
