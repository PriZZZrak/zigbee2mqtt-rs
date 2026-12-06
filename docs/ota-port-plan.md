# OTA port plan

Status (2026-12-06):

- **OFFLINE PASS: not yet claimed** — O1–O6 code is present, but the mandatory
  offline differential/fault/non-blocking matrix in section 8 is not complete.
- **HIL BLOCKED: yes** — no verified OTA-capable test device is paired.
- **LIVE PASS: no** — no hardware OTA has been attempted.
- **PRODUCTION OTA GO: no** — requires LIVE PASS and a separate decision.

External JS is tracked separately in
[the external JS port plan](external-js-port-plan.md).

## 0. Decisions (2026-12-06)

- Runtime gate `advanced.enable_ota`, default **false**. The gate and the
  automatic-check opt-in are local keys outside the pinned upstream settings
  schema; the AJV-compatible validator accepts additional properties. No
  separate OTA binary, crate or Cargo feature without measured need.
- While the gate is off, every OTA request returns an explicit disabled error;
  no automatic checks, no automatic update and no downgrade.
- Automatic checks stay disabled until a live HIL acceptance. They also
  require the separate opt-in `ota.enable_automatic_update_check=true`
  (default false); manual checks are explicit requests and updates are always
  explicit.
- Firmware source policy: official zigbee-OTA index by default; local override
  index and local files under the allowed data directory; operator HTTPS URLs
  only with an explicit request and the gate enabled.
- Validate SHA-512, OTA header, manufacturer/image type/version, hardware
  compatibility and size. SHA-512 from an untrusted index proves file
  integrity, not manufacturer authenticity. Do not build a signing
  infrastructure.
- Offline mode must never download firmware.
- Reuse `genOta`, adapter `wait_for`, `Endpoint::command_response`, the Zigbee
  transport, scheduler, HTTPS fetcher, logging and Remote Observability. No
  second stack, telemetry system or crate without justification.
- Never resume a potentially dangerous OTA automatically after a link loss,
  bridge stop or reboot; reconcile with the device first.

This plan covers firmware OTA: the Zigbee OTA server in the Rust bridge, the
herdsman-equivalent device state machine, firmware index/image handling, MQTT
and Home Assistant API, and the required tests/HIL. It does not port external
JavaScript.

## 1a. Passive OTA inventory (2026-12-06, no device commands)

Read-only review of `bridge/devices`, the pinned converter definitions and the
official zigbee-OTA `index.json` (1,039 entries, fetched 2026-12-06). No
`genOta` command, OTA request or firmware transfer was sent.

| IEEE | manufacturer / modelID | definition | `definition.ota` | output `genOta` | official-index match | confidence |
|---|---|---|---|---|---|---|
| `0xa4c13887bf43cc0f` | `_TZE200_locansqn` / TS0601 | Nous `SZ-T04` | absent | yes (EP1) | no entry for this manufacturerName/modelId | none |
| `0x60a423fffe6eca31` | `_TZ3000_axpdxqgu` / TS0041 | Moes `ZT-B-EU1` | absent | yes (EP1) | no entry | none |
| `0x84b4dbfffe8c17b5` | `_TZ3000_gbm10jnj` / TS0043 | Moes `ZT-B-EU3` | absent | yes (EP1/2) | no entry | none |
| `0x404ccafffe5c4ce0` | LYTKO / L101Ze.v2 | external `L101Ze_z2m.js` | absent | no | no entry | none |
| `0x1020bafffef50ee8` | LYTKO / L101Ze.v2-TT | external `L101Ze_z2m.js` | absent | no | no entry | none |
| `0x00124b0024c2d400` | coordinator | — | — | — | — | n/a |

The `genOta` output cluster alone does not prove a safe update: without
`definition.ota` and a matching image (manufacturer code/image type/hardware/
version) no automatic or operator OTA is considered verified. Current status:

**HIL BLOCKED — NO VERIFIED OTA DEVICE.**

This does not block offline implementation or the mandatory offline
verification; it does block LIVE PASS and PRODUCTION OTA GO. Buying a test
device is not required for the offline work.

## 1. Current state (evidence)

| Piece | Current behavior | Gap |
|---|---|---|
| `definition.ota` / `otaExtraMetas()` | Parsed from converter definitions; `otaExtraMetas()` feeds matching | None for the offline flow |
| ZCL `genOta` | Full cluster catalog generated from herdsman 11.2.0 | Commands used by the flow are covered by the fake-adapter test |
| Adapter `wait_for` | `wait_for_zcl`/`cancel_wait` bind the existing Z-Stack waitress | Multi-page/repeated-request tests still thin |
| `Endpoint::command_response` | Used for notify/query/block/upgrade responses | — |
| OTA settings | `ota.*` wired into the extension and session, including the separate automatic-check opt-in | Paused-clock tests pending |
| HA update entity | Discovery/command topic and `update.*` state/progress mapping | Payload differential pending |
| OTA implementation | Offline O1–O6 implemented; live HIL blocked | See test matrix and implementation status |

Upstream sources:

- `lib/extension/otaUpdate.ts` (MQTT API, auto-check, progress/state);
- `zigbee-herdsman/src/controller/helpers/ota.ts` (index/image/parse/block
  stream);
- `zigbee-herdsman/src/controller/model/device.ts:1495-1899`
  (`checkOta`/`updateOta`/`schedule`/`abort`/`notify`/`upgradeEnd`);
- tests: `test/extensions/otaUpdate.test.ts` (32 cases),
  `zigbee-herdsman/test/device-ota.test.ts` (79), and the four OTA fixtures in
  `zigbee-herdsman/test/data/` (including padded/signed and Telink AES).

## 2. Upstream architecture

1. **Image/index layer** (`controller/helpers/ota.ts`):
   - index from the zigbee-OTA GitHub `index.json` (or `index1.json` for
     downgrade), a local/override index, or an operator URL;
   - firmware from HTTPS URL or a local file under the data directory;
   - SHA-512 validation, Zigbee OTA header/sub-element parsing, manufacturer
     quirks (Insta/Dresden/Legrand/Bosch/CoolKit), image matching by
     manufacturer/image type/version, model/manufacturer/hardware/
     otaHeaderString, `force` and downgrade;
   - image block/page payload construction respecting
     `default_maximum_data_size`.
2. **Device state machine** (`device.ts`):
   - `checkOta`, `updateOta`, `scheduleOta`, `unscheduleOta`, `abortOta`,
     `findMatchingOtaImage`;
   - `imageNotify` → wait `queryNextImageRequest` → `queryNextImageResponse`;
   - wait `imageBlockRequest`/`imagePageRequest` → stream
     `imageBlockResponse` with response delay;
   - wait `upgradeEndRequest` → `upgradeEndResponse` (or default response on
     failure), wait up to 120 s for `deviceAnnounce`, return new version;
   - per-device in-progress/scheduled state, abort signal, request timeouts up
     to one hour for special manufacturers.
3. **Bridge extension** (`otaUpdate.ts`):
   - requests `device/ota_update/{check,update,schedule,unschedule}`
     (+`/downgrade`, `/abort`), URL/hex/file-name payloads and data settings;
   - hex firmware written under `<data>/ota/`;
   - `update` state (`updating|idle|available|scheduled`), progress,
     remaining, installed/latest version, source, release notes;
   - automatic check on device `queryNextImageRequest`, interval and disable
     flags;
   - re-interview and re-configure after a successful update.

## 3. Feasibility constraints

- Pure Rust; no C/C++/assembly crypto or native application libraries.
  SHA-512 can use a pure-Rust RustCrypto crate, consistent with the existing
  rustls-rustcrypto TLS provider.
- HTTPS must reuse the bounded pure-Rust fetcher used by converter artifacts;
  no Node or shell tools.
- Image parsing/hash may run on a bounded blocking worker; the bridge event
  loop must stay responsive and MQTT/report/converter traffic must continue.
- Firmware is third-party content: download at runtime into the data
  directory, never commit images, cap size/retention, verify SHA-512.
- No OTA on the coordinator, no NV/PAN/channel/key changes, no automatic
  downgrade, one OTA per device, bounded global concurrency.
- Live acceptance needs a dedicated OTA-capable device and an authorized
  window; do not test OTA on the production network.

## 4. Implementation plan

### O1 — Image and index layer (pure Rust)

- Add `crates/zigbee-apiarist/src/controller/helpers/ota.rs` (or a dedicated
  `ota` module) with:
  - `set_ota_configuration(data_dir, override_index)`;
  - `parse_ota_header`, `parse_ota_sub_element`, `parse_ota_image`;
  - index fetch/merge (main + override) and image matching;
  - block/page payload construction and manufacturer quirks.
- Firmware source: HTTPS URL or local path under `<data>/ota`; SHA-512 check,
  size caps, path-traversal guards, no arbitrary scheme.
- Port the upstream parser/helper tests and use the four `.ota` fixtures.
- Node/Rust differential for parse + matching output.
- Acceptance: identical parse/match results to upstream for all fixtures.

### O2 — ZCL/device transport

- Verify `genOta` encoders/decoders: `queryNextImageRequest/Response`,
  `imageNotify`, `imageBlockRequest/Response`, `imagePageRequest`,
  `upgradeEndRequest/Response`, `defaultRsp`.
- Use adapter `wait_for` for incoming OTA commands and
  `Endpoint::command_response` for responses; add waiter registration and
  cancellation with bounded timeouts.
- Verify `queryNextImageRequest` reaches the extension as a device message
  (`commandQueryNextImageRequest`), preserving the transaction sequence number
  used in the response.
- Build a fake ZNP OTA device test covering query → notify → block/page stream
  → upgrade end → announce, chunk boundaries, retries/timeouts.
- Acceptance: the full fake-device flow works without hardware.

### O3 — Device OTA state machine

- Implement the herdsman device surface: `find_matching_ota_image`,
  `check_ota`, `update_ota`, `schedule_ota`, `unschedule_ota`, `abort_ota`,
  `ota_extra_metas` use, per-device `scheduled_ota`/`ota_in_progress`.
- Image notify/query handshake, block/page streaming with
  `image_block_response_delay`, progress/remaining, abort (`ABORT` response),
  upgrade-end response/default response, announce wait, re-interview/
  re-configure after success.
- One OTA per device; global bounded concurrency; explicit errors for missing
  endpoint/OTA support/already in progress; no coordinator OTA.
- Tests: port the 79 `device-ota.test.ts` cases (or map each one), fake ZNP
  timing/abort/timeouts.
- Acceptance: all ported cases pass; no blocking of reports/MQTT.

### O4 — Bridge extension and MQTT/HA API

- Add `extensions/ota_update.rs` with request dispatch for
  `device/ota_update/{check,update,schedule,unschedule}` and
  `.../downgrade`, `.../abort`; URL, hex/file-name and data-setting payloads.
- Write hex firmware to `<data>/ota/`, clean up on unschedule, publish
  `bridge/response/device/ota_update/...` and errors matching upstream.
- Maintain `update` state/progress/remaining/installed/latest/source/release
  notes, automatic check on device request, interval/disable flags.
- Wire re-interview/re-configure after update and align HA update entity
  state/command mapping.
- Tests: port the 32 `otaUpdate.test.ts` cases, retained state/response
  topics, restart cleanup of `updating`.
- Acceptance: Node/Rust request/response and state payloads match.

### O5 — Operations and safety

- Feature gate: add `advanced.enable_ota` (or equivalent) default off until HIL
  passes, then align with upstream behavior.
- Firmware storage under `<data>/ota`, maximum size, retention/cleanup; never
  in git.
- HTTPS-only remote URLs, override index support, offline mode must not fetch.
- Concurrency/limits: one active OTA per device, bounded queue, no blocking of
  reports/MQTT/converter worker; progress/failure logs.
- No NV/PAN/channel/key changes; no automatic downgrade; abort sends `ABORT`.
- Metrics: state, bytes, progress, remaining, failures; no firmware bytes in
  diagnostics.
- Acceptance: documented limits, no secret/firmware retention.

### O6 — Tests, differential and HIL

- Unit/golden: parser, index merge, matching, SHA-512 failures, malformed
  images, manufacturer quirks.
- Fake ZNP full flow and abort/timeout cases.
- Node/Rust differential: image parse and OTA extension request/response with
  deterministic clock.
- Offline end-to-end with a local index and fake device.
- Authorized HIL on a **dedicated** OTA-capable device (not production):
  check, update, abort, resume, failure path; measure report latency, HTTP/
  health responsiveness and RSS/VmPeak, and confirm other devices keep
  reporting.
- Acceptance: no report/health stall equal to OTA duration; exact payloads;
  no claim of universal device compatibility.

### 4.1 Failure policy (must be tested)

| Condition | Required behavior |
|---|---|
| Operator abort | Send `ABORT` in the next `imageBlockResponse`; stop the session; state `available`; no auto retry |
| Request/block timeout | End the session with an explicit error; no automatic resume |
| Duplicate/repeated block/page request | Recompute the requested offset; safe resend, bounded retries |
| Link loss / device leave | Stop the session, clean `updating`, wait for a new device request |
| Bridge stop during OTA | Abort the worker, remove progress/remaining, leave `update.state=idle` at next start |
| Routerich reboot | On start, clear stale `updating`; never resume automatically; verify device state first |
| Device returns a different firmware | Re-interview/re-configure; report the observed version, do not assume success |
| No image / unsupported device | Explicit `NO_IMAGE_AVAILABLE`/error, no fake success |

Persistence of every OTA block across reboot is not required; safe abort and
re-initialization are. After recovery, reconcile by a new check/interview, not
by replaying a stale session.

### 4.2 Routerich storage constraints

- Check free space before download; reserve headroom for the image, temp copy
  and existing data.
- Cap image size and the number of retained images; prune old/unscheduled
  files.
- Download/write atomically (temp file + rename), remove temp files on failure.
- Never fill the overlay; large firmware must not be loaded into memory
  unnecessarily (stream blocks from disk where possible).
- Keep OTA concurrency bounded and preserve Zigbee/MQTT/report processing.

## 5. Upstream behaviour mapping (not a mechanical case copy)

The matrix records what is covered, what is replaced by an equivalent Rust
test, what is not applicable to this architecture, and what remains limited.
It is deliberately not a claim that all 79 `device-ota` `it` cases and the
`otaUpdate` `it` cases (32 `it`, 51 executed rows) were copied.

| Upstream area | Rust coverage / equivalent | Not applicable | Remaining limitation |
|---|---|---|---|
| OTA header, sub-element and image parse | `helpers/ota.rs` parses all four upstream fixtures (padded/signed, manufacturer tags, Telink AES); 6 unit tests | Node `Buffer` zero-copy is replaced by bounded range reads | None observed on the fixtures |
| SHA-512 validation and tamper detection | `OtaFirmware::from_bytes` / `from_file` stream-hash the whole file; test flips a byte and expects failure | — | Hash from an untrusted index proves integrity, not vendor authenticity |
| Index parse, model/manufacturer/hardware matching, `force`, upgrade/downgrade | `parse_ota_index`, `find_matching_image`, `image_available`; tests cover match/mismatch/version | Upstream `index1.json` downgrade URL is wired but not exercised live | Override-index metadata filling is code-covered, not fixture-differential |
| Block/page payload and manufacturer quirks | `build_image_block_payload`; tests cover 50-byte chunks, Insta 40-byte, Legrand offset/reset hack, page window and final short block | — | Bosch/CoolKit timeout branches are code-only (no fixture device) |
| `imageNotify` → `queryNextImageRequest` → response | `Device::notify_ota`; fake adapter test asserts notify/query response and TSN | Upstream EventEmitter becomes an adapter waiter | Real-device discovery timing not measured |
| Block/page stream | `OtaSession` with bounded waiters/cancel and response delay; fake adapter covers one block and success | Upstream generator/`Promise.race` is replaced by `tokio::select!` | Multi-page and repeated-block retry paths lack dedicated tests |
| `upgradeEndRequest` success, announce wait, re-interview | Success response and 5 s re-interview implemented; announce wait 120 s in the extension | — | Announce wait is in the bridge layer, not the herdsman model |
| Abort | `abort_ota` + `ABORT` block status; test asserts the status frame | — | Abort while no block request is pending waits for the request timeout |
| Failed upgrade status/default response | Code sends `defaultRsp` and returns the status name | — | No test for every `Zcl.Status` value |
| Timeouts/link loss/bridge stop | Waiter timeouts end the session; stop sets abort flags; start clears stale `updating` | Per-block persistence across reboot is intentionally not implemented | No fault-injection test for a killed bridge mid-transfer |
| MQTT `device/ota_update/{check,update,schedule,unschedule}` + abort/downgrade | `extension/ota_update.rs` dispatch, responses, gate errors, hex/url payloads, state/progress | Upstream deprecated string payload accepted for compatibility | Upstream extension fixture suite not yet ported |
| Automatic check interval and disable flags | Per-device `last_checked`, `update_check_interval`, device/global disable flags and the separate `ota.enable_automatic_update_check` opt-in | — | No paused-clock test yet |
| HA update entity | Existing `homeassistant.rs` discovery test; state template consumes `update.*` | — | Progress/state payload differential missing |
| Storage/free space/atomic files/retention | Temp file + rename, 8 MiB cap, 8-file retention, `statvfs` headroom before download, streaming body to disk | — | `statvfs` is Unix-only; non-Unix reports unknown free space |
| Live acceptance | — | — | **HIL BLOCKED — NO VERIFIED OTA DEVICE**; no production OTA claim |

Component test commands (these are not the full OFFLINE PASS gate; see
section 8.2):

```bash
cargo test -p zigbee-apiarist controller::helpers::ota
cargo test -p zigbee-apiarist ota_
cargo test -p z2m-rs extension::ota_update
```

## 5a. Offline implementation evidence

- `crates/zigbee-apiarist/src/controller/helpers/ota.rs` — header/element/image
  parser, file-backed range reads, SHA-512, index parse/match, block payload,
  manufacturer quirks, four-fixture tests.
- `crates/zigbee-apiarist/src/controller/model/device.rs` — `findMatchingOtaImage`,
  `checkOta`, `updateOta`, `abortOta`, `scheduleOta`, `unscheduleOta`,
  `#waitForOtaCommand`, `#notifyOta`, `OtaSession`; fake-adapter success and
  abort tests.
- `crates/zigbee-apiarist/src/controller/model/entity.rs` — `wait_for_zcl` /
  `cancel_wait` boundary.
- `crates/zigbee-apiarist/src/adapter/z_stack/runtime_adapter.rs` — binds the
  existing Z-Stack `wait_for`/waitress to the model boundary.
- `crates/z2m-rs/src/extension/ota_update.rs` — MQTT API, gate, state/progress,
  automatic check, scheduling, storage, streaming download, bounded
  concurrency.
- `crates/z2m-rs/src/converter/http.rs` — absolute-URL HTTPS GET and streaming
  download reusing the existing pure-Rust TLS stack.
- `crates/z2m-rs/src/util/settings.rs` / `settings.schema.json` —
  `advanced.enable_ota=false` default.

## 6. Security and non-goals

- OTA is not enabled by default until the HIL gate passes; no production OTA
  without explicit approval.
- No firmware redistribution; images are fetched from the configured source at
  runtime.
- No arbitrary local paths outside the data directory; validate image size,
  SHA-512 and header before streaming.
- No coordinator OTA, no downgrade by default, no NV/PAN/channel/key changes.
- No C/C++/assembly crypto; pure-Rust SHA-512 and HTTPS only.
- Known limits: device/manufacturer-specific quirks and recovery behavior
  require real hardware; offline tests do not prove firmware acceptance.

## 7. Implementation status

| Phase | Implementation | Evidence today | OFFLINE PASS remaining |
|---|---|---|---|
| O1 image/index | Present | Parser/index/matching/block/SHA-512; four fixtures; file-backed reads | Node oracle differential for parse and matching; malformed corpus |
| O2 ZCL/transport | Present | `wait_for_zcl`/cancel, notify/query/block/page/upgrade-end; fake adapter | Fake ZNP full flow (not just fake adapter), transaction/TSN edge cases |
| O3 device state machine | Present | Session, abort, schedule/unschedule; success and abort tests | Page/repeated-block, timeout, link loss, restart/no-auto-resume tests |
| O4 bridge/MQTT/HA | Present | API, state/progress, auto-check opt-in, re-interview | MQTT response and HA `update` payload parity against pinned upstream |
| O5 operations/safety | Present | Gate off by default, 8 MiB cap, retention, free-space check, atomic writes, bounded concurrency, no coordinator | Measured non-blocking evidence (report/MQTT/health latency, RSS) during transfer |
| O6 tests/differential | Partial | Unit/fixture/fake-adapter tests; no Node differential yet | Mandatory matrix in section 8 |
| HIL/rollout | Blocked | Passive inventory only; no OTA command sent | Dedicated device + authorized window (LIVE PASS) |

Code presence is not OFFLINE PASS. The acceptance criterion is functional
parity plus evidence that OTA does not block the bridge's main Zigbee/MQTT
processing, not a count of copied upstream tests.

## 8. Acceptance and permissions

### 8.1 Final status model

The plan uses four independent statuses; a lower status must not be described
as a higher one.

| Status | Definition | Current state |
|---|---|---|
| **OFFLINE PASS** | O1–O6 implemented; the offline verification matrix below and the pinned Node oracle differential pass; non-blocking evidence recorded | **Not claimed** |
| **HIL BLOCKED** | No confirmed OTA-capable test device and/or no authorized hardware window | **Yes** |
| **LIVE PASS** | A real OTA was executed and verified on a dedicated device in a separately authorized window | **No** |
| **PRODUCTION OTA GO** | LIVE PASS succeeded, the rollback/recovery procedure is documented, and a separate production decision was made | **No** |

Current production stays on `0.1.0-rc22-r6`; the plan does not authorize an
upgrade or any production OTA change.

### 8.2 Mandatory offline verification (OFFLINE PASS gate)

Every row must be covered by an equivalent Rust test or a committed
oracle/differential fixture. The criterion is functional parity and
non-blocking behavior, not a formal count of copied upstream tests.

| Area | Required verification | Required evidence |
|---|---|---|
| Parser | OTA magic/prefix, header fields, optional fields, sub-elements, Telink AES, total-size/offset bounds | All four upstream `.ota` fixtures match the pinned Node `parseOtaImage` (header, element list, offsets, raw length); malformed inputs return identical success/error classification |
| Matching | manufacturer code, image type, version window, modelId, manufacturerName, hardware min/max, `otaHeaderString`, `force`, upgrade vs downgrade | Table-driven Rust tests plus Node oracle cases using a local index; selected entry and `available` result match upstream for match/mismatch/force/downgrade |
| Manufacturer quirks | Insta/Dresden 40-byte chunks, Legrand max-size and offset-50 reset hack, Bosch/CoolKit timeout branches | Block payloads generated by the pinned upstream `OtaSession` for each manifest match Rust byte-for-byte (offset, dataSize, data, TSN) |
| Malformed firmware | no magic, truncated header/element, size mismatch, bad SHA-512, oversized file, path traversal, non-HTTPS URL | Rust rejects with a bounded explicit error; no panic, no partial activation, temp/partial files removed; error class compared with upstream where it has a defined error |
| Fake ZNP full flow | scripted ZNP end device: `queryNextImageRequest` → `imageNotify` → block/page stream → `upgradeEndRequest` → device announce, including TX/RX TSNs | End-to-end test over the ZNP/PTY fake, not only the model fake adapter; all emitted ZCL frames and final state asserted |
| Block/page | 50-byte default, manufacturer chunk sizes, page offsets/size, final short block, `default_maximum_data_size`, repeated `imageBlockRequest` | Byte-level block payload fixtures; repeated request is served deterministically; no busy loop or unbounded retry |
| Abort | operator abort while a transfer is active; ABORT status in the next block response | Session ends, state returns to `available`, no automatic retry, no success response |
| Timeout/link loss | block request timeout, upgrade-end wait, 60 s notify wait, device leave/adapter disconnect | Bounded timeout error, session cleanup, no auto-resume; a later device request starts a fresh reconciliation |
| Restart/reboot | bridge stop during OTA; process restart with `state.json` containing `updating`; stale progress/remaining | On start `updating` becomes `idle`, progress/remaining removed, no automatic resume; a new check/announce is required before another transfer |
| MQTT/HA payload parity | `device/ota_update/{check,update,schedule,unschedule}` success/error payloads, abort/downgrade, `update` state/progress/remaining/installed/latest/source/release notes; HA discovery `update` entity and state template | Node upstream extension payload fixtures compared with Rust responses and retained state; HA discovery object and command/state topics match |
| Non-blocking | OTA transfer runs outside the bridge event loop; bounded waits/queues; other devices keep reporting; MQTT/health/frontend stay responsive | Measurement during a fake/full offline transfer: report and MQTT latency do not stall for the transfer duration, health/frontend respond, RSS/VmPeak bounded, no unbounded queue growth |
| Safety limits | gate off by default, no automatic checks until opt-in, no coordinator OTA, free-space check, size/file-count caps, atomic writes, path confinement | Tests/assertions for each limit; no secrets/firmware committed; no real device commands |

### 8.3 Pinned Node oracle differential

Use the repository's pinned upstream checkouts and Node toolchain; do not
download new sources per session.

- Upstream pins: `zigbee-herdsman` v11.2.0 (`c1a54e3d`) and
  `zigbee2mqtt` 2.14.3 (`3c841fdf`) under `.upstream/`.
- Toolchain: Node `v24.22.2` and `tsx 4.23.15` via `/config/.local/bin`.
- Add an `ota` handler to `tools/oracle/packages/` and register it in
  `tools/oracle/run.mjs`.
- Generate committed fixtures into
  `crates/zigbee-apiarist/tests/fixtures/ota.json` (or a split parser/block
  fixture) and compare them from a Rust differential test.
- `cargo test` must read only committed fixtures; Node is needed only to
  regenerate them or to run the live oracle.

Feasible oracle surfaces:

1. **Parser** — call pinned `parseOtaHeader`, `parseOtaSubElement`,
   `parseOtaImage` (or `getOtaFirmware` for prefixed files) on the four
   fixtures and serialize header/elements/raw length.
2. **Matching** — call the pinned `Device.prototype.findMatchingOtaImage`
   with a local index and a synthetic `{modelID, manufacturerName}` object;
   serialize the selected entry. `getOtaIndex` can read a local index after
   `setOtaConfiguration`.
3. **Block quirks** — drive the pinned `OtaSession` with a fake endpoint and
   fake `waitForOtaCommand`; capture every `imageBlockResponse` payload. This
   exercises the real internal `buildImageBlockPayload`, including
   manufacturer quirks, page windows and final short blocks.
4. **MQTT/HA payloads** — instantiate the pinned `OTAUpdate` extension with
   fake `mqtt`, `state`, `publishEntityState` and a fake device, or commit
   payload fixtures produced by that harness. Compare `check`/`update`/
   `schedule`/`unschedule` responses and the published `update` object.

If an oracle surface is impossible without mutating upstream or faking an
unsafe amount of state, record the exact reason and replace it with a
documented Rust equivalence test; do not claim differential coverage.

### 8.4 Non-blocking acceptance

The OTA worker must not hold the bridge event loop, a lock across `.await`, or
unbounded memory/queues. Acceptance evidence includes:

- a timed offline transfer with another device reporting concurrently;
- report p50/p95, MQTT publish/consume latency and health/frontend response
  before and during the transfer;
- RSS/VmPeak and OTA file size/retention observations;
- no stall equal to the transfer duration and no unbounded queue growth.

The existing bounded session, response delay, worker separation and
concurrency limit are implementation foundations; the measurement is still a
required OFFLINE PASS item.

### 8.5 Permissions and prohibitions

- Do **not** flash a real device, start an OTA automatically, perform a
  downgrade, or change Zigbee network parameters (PAN ID, channel, network
  key, NV) as part of this plan.
- Do **not** edit production data/configuration, restart the production
  service, or deploy a new binary without separate explicit authorization.
- Keep production on the current stable version until a separate decision.
- LIVE PASS requires a dedicated OTA-capable device and an explicitly
  authorized window, with backup and rollback.
- Any real-device result must record hardware, binary hashes, exact commands,
  measurements and rollback; offline tests do not establish production
  readiness.

### 8.6 Closed decisions and remaining limits

Closed 2026-12-06:

- feature gate `advanced.enable_ota=false`; no separate binary/feature;
- no automatic checks/updates/downgrades before HIL; explicit disabled errors;
- default official index, local override/files, operator HTTPS only with the
  gate enabled; SHA-512/header/version/hardware/size validation; no signing;
- offline mode never downloads;
- bounded concurrency, storage caps and atomic downloads;
- reuse existing Zigbee/ZCL/adapter/scheduler/HTTPS/observability pieces;
- HIL is blocked until a verified device exists; offline implementation
  proceeds without hardware.

Remaining limits:

- No verified OTA-capable device is currently paired; no HIL date.
- Device/manufacturer quirks and post-update recovery require real hardware.
- The mandatory offline matrix and Node oracle differential are not complete;
  therefore OFFLINE PASS is not claimed.
- Porting all 79+32 upstream cases is not required; the mapping matrix in
  section 5 records covered, equivalent, not-applicable and limited cases.

## 9. Result

This document is the single status source for OTA. The result of the current
change is a corrected acceptance plan and status split:

- O1–O6 code is present, but **OFFLINE PASS is not claimed** until the matrix
  in section 8.2 and the oracle differential in section 8.3 pass.
- **HIL BLOCKED** remains the correct hardware status.
- **LIVE PASS** and **PRODUCTION OTA GO** require a dedicated device, an
  authorized window and a separate decision; this plan grants neither.
- Production remains unchanged.

Next work is the verification matrix, starting with the pinned Node oracle for
parser, matching and block quirks, followed by fake ZNP full-flow, fault/
restart tests, MQTT/HA payload fixtures and non-blocking measurements.
