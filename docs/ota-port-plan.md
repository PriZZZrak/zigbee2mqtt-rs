# OTA port plan

Status (2026-12-07):

- **OFFLINE PASS: yes** — O1–O6 and the mandatory offline matrix in section 8
  pass, including committed Node-oracle differential fixtures, fake-ZNP flow,
  fault/restart tests and non-blocking measurements.
- **HIL BLOCKED: yes** — no verified OTA-capable test device is paired.
- **LIVE PASS: no** — no hardware OTA has been attempted.
- **PRODUCTION OTA GO: no** — requires LIVE PASS and a separate decision.

External JS is tracked separately in
[the external JS port plan](external-js-port-plan.md).

Current production runs the `0.1.2-rc1` validation build (`0.1.1-r1` is the
rollback baseline) and OTA remains disabled. The committed oracle fixtures were
generated at herdsman 11.2.0 / z2m 2.14.3; current pins are 11.3.0 / 2.14.4.
The fixtures remain the pinned differential baseline, not a claim that OTA
behaviour was re-measured on hardware.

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
| OTA header, sub-element and image parse | Four upstream fixtures and pinned Node `parseOtaImage` differential (`differential_ota`) | Node `Buffer` zero-copy is replaced by bounded range reads | None observed on the fixtures |
| SHA-512 validation and tamper detection | `OtaFirmware::from_bytes` / `from_file` stream-hash the whole file; test flips a byte and expects failure | — | Hash from an untrusted index proves integrity, not vendor authenticity |
| Index parse, model/manufacturer/hardware matching, `force`, upgrade/downgrade | Pinned `Device.checkOta` oracle covers match/mismatch/extra overrides/hardware/version window/force/downgrade | Upstream `index1.json` downgrade URL is wired but not exercised live | Override-index metadata filling is code-covered, not fixture-differential |
| Block/page payload and manufacturer quirks | Pinned `OtaSession` oracle and Rust tests cover default/Insta/Dresden/Legrand/Bosch/CoolKit sizes, page windows, short tail and zero-size edge | — | No fixture device for manufacturer-specific session timeout values |
| `imageNotify` → `queryNextImageRequest` → response | Fake adapter and fake-ZNP tests assert notify/query, TSNs and frames | Upstream EventEmitter becomes an adapter waiter | Real-device discovery timing part of HIL |
| Block/page stream | Repeated blocks, multiple pages, short tail, late requests and no-progress guard covered | Upstream generator/`Promise.race` is replaced by `tokio::select!` | — |
| `upgradeEndRequest` success, announce wait, re-interview | Early announce, timeout (error, not success) and 5 s re-interview covered | — | Announce wait is in the bridge layer, not the herdsman model |
| Abort | `abort_ota` + `ABORT` block status; test asserts the status frame | — | Abort while no block request is pending waits for the request timeout |
| Failed upgrade status/default response | Code sends `defaultRsp` and returns the status name | — | No test for every `Zcl.Status` value |
| Timeouts/link loss/bridge stop | Block timeout, adapter disconnect, announce timeout, stale-state restart cleanup and unschedule-on-failure covered | Per-block persistence across reboot is intentionally not implemented | Killed-process mid-transfer remains a HIL/operational check |
| MQTT `device/ota_update/{check,update,schedule,unschedule}` + abort/downgrade | Committed payload goldens from pinned 2.14.3 plus Rust dispatch/state tests | Upstream deprecated string payload accepted for compatibility | — |
| Automatic check interval and disable flags | Per-device `last_checked`, interval boundaries, device/global disable flags and separate `ota.enable_automatic_update_check` opt-in | — | — |
| HA update entity | Pinned 2.14.3 discovery payload compared field-by-field in the HA test | — | — |
| Storage/free space/atomic files/retention | Temp file + rename, 8 MiB cap, 8-file retention, `statvfs` headroom before download, streaming body to disk | — | `statvfs` is Unix-only; non-Unix reports unknown free space |
| Live acceptance | — | — | **HIL BLOCKED — NO VERIFIED OTA DEVICE**; no production OTA claim |

Offline acceptance commands:

```bash
cargo test -p zigbee-apiarist controller::helpers::ota
cargo test -p zigbee-apiarist ota_
cargo test -p zigbee-apiarist --test differential_ota
cargo test -p zigbee-apiarist --test adapter_zstack_suite ota_full_flow_over_fake_znp
cargo test -p z2m-rs extension::ota_update
cargo test -p z2m-rs --test ota_nonblocking
cargo test -p z2m-rs --test homeassistant discovers_ota_update_entity_when_definition_has_ota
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

| Phase | Implementation | OFFLINE PASS evidence | Status |
|---|---|---|---|
| O1 image/index | Done | Parser/index/matching/block/SHA-512; four fixtures; Node parser/matching differential (`differential_ota.rs`) | PASS |
| O2 ZCL/transport | Done | `wait_for_zcl`/cancel, notify/query/block/page/upgrade-end; fake adapter and fake-ZNP transport flow, late requests | PASS |
| O3 device state machine | Done | Repeated blocks, multiple pages, short tail, abort, timeout, link loss, schedule/unschedule | PASS |
| O4 bridge/MQTT/HA | Done | API, state/progress, auto-check opt-in, re-interview; MQTT/HA payload goldens from pinned 2.14.3 | PASS |
| O5 operations/safety | Done | Gate off by default, 8 MiB cap, retention, free-space check, atomic writes, bounded concurrency, no coordinator; non-blocking MQTT/HTTP/model/job test | PASS |
| O6 tests/differential | Done | Unit/fixture/fake-adapter/fake-ZNP tests, Node oracle fixtures, paused-clock/restart/link-loss tests | PASS |
| HIL/rollout | Blocked | Passive inventory only; no OTA command sent | HIL BLOCKED |

OFFLINE PASS is backed by functional parity tests and differential fixtures,
not by a count of copied upstream cases; the remaining blocker is hardware
acceptance (LIVE PASS).

## 8. Acceptance and permissions

### 8.1 Final status model

The plan uses four independent statuses; a lower status must not be described
as a higher one.

| Status | Definition | Current state |
|---|---|---|
| **OFFLINE PASS** | O1–O6 implemented; the offline verification matrix below and the pinned Node oracle differential pass; non-blocking evidence recorded | **Yes** |
| **HIL BLOCKED** | No confirmed OTA-capable test device and/or no authorized hardware window | **Yes** |
| **LIVE PASS** | A real OTA was executed and verified on a dedicated device in a separately authorized window | **No** |
| **PRODUCTION OTA GO** | LIVE PASS succeeded, the rollback/recovery procedure is documented, and a separate production decision was made | **No** |

Current production runs the `0.1.2-rc1` validation build; the plan does not
authorize any production OTA change.

### 8.2 Mandatory offline verification (OFFLINE PASS gate)

Every row must be covered by an equivalent Rust test or a committed
oracle/differential fixture. The criterion is functional parity and
non-blocking behavior, not a formal count of copied upstream tests.

| Area | Required verification | Evidence (OFFLINE PASS) |
|---|---|---|
| Parser | OTA magic/prefix, header fields, optional fields, sub-elements, Telink AES, total-size/offset bounds | `differential_ota::parser_matches_pinned_node_oracle` compares four upstream `.ota` fixtures with pinned `parseOtaImage` (header, elements, element hashes, raw length) |
| Matching | manufacturer code, image type, version window, modelId, manufacturerName, hardware min/max, `otaHeaderString`, `force`, upgrade vs downgrade | `differential_ota::matching_and_availability_match_pinned_node_oracle` covers match/mismatch/extra overrides/hardware/version window/force/downgrade against pinned `Device.checkOta` |
| Manufacturer quirks | Insta/Dresden 40-byte chunks, Legrand max-size and offset-50 reset hack, Bosch/CoolKit branches | `differential_ota::block_payloads_match_pinned_node_oracle` drives the pinned `OtaSession` and compares block payload bytes for every quirk case |
| Malformed firmware | no magic, truncated header/element, size mismatch, bad SHA-512, oversized file, path traversal, non-HTTPS URL | `controller::helpers::ota` unit tests cover invalid/truncated/tamper/oversize and path/name guards; no partial activation |
| Fake ZNP full flow | `queryNextImageRequest` → `imageNotify` → block/page stream → `upgradeEndRequest` → announce, TX/RX TSNs | `adapter_zstack_suite::ota_full_flow_over_fake_znp` runs over the scripted ZNP wire, including repeated blocks, page request, late request and end-device announce route discovery; announce waiter ordering/timeout is tested in `extension::ota_update::tests::announce_*` |
| Block/page | default/manufacturer chunk sizes, page offsets/size, final short block, `default_maximum_data_size`, repeated requests | `ota_repeated_blocks_and_short_tail`, `ota_multiple_pages_then_upgrade_end`, block differential cases; page loop rejects an empty/no-progress block |
| Abort | operator abort while active; ABORT status in next block | `ota_abort_sends_abort_block_status` |
| Timeout/link loss | block timeout, upgrade-end wait, notify wait, adapter disconnect | `ota_block_timeout_is_bounded_and_not_success`, `ota_link_loss_is_bounded_and_not_success`, paused-clock announce timeout |
| Restart/reboot | stale `updating`, progress/remaining, no auto-resume | `restart_cleanup_clears_updating_and_progress`; schedule state is in-memory only (`ota_schedule_is_explicit_and_not_persisted`); failures unschedule instead of retrying |
| MQTT/HA payload parity | check/update/schedule/unschedule success/error, state/progress, HA update entity | `crates/z2m-rs/tests/fixtures/ota_payloads.json` from pinned 2.14.3; `mqtt_and_state_payloads_match_pinned_node_oracle` and the HA discovery test compare all update fields |
| Non-blocking | OTA outside the event loop; reports/MQTT/health/frontend/converter jobs continue | `ota_nonblocking::long_fake_ota_keeps_reports_mqtt_http_and_jobs_moving` runs 40 blocks with concurrent model lookups, real in-process MQTT publishes, HTTP pings and a blocking job; no stall for the transfer duration |
| Safety limits | gate off by default, no automatic checks until opt-in, no coordinator OTA, free-space/size/file caps, atomic writes, path confinement | Unit assertions and code guards; no secrets/firmware committed; no real device commands |

### 8.3 Pinned Node oracle differential

Use the repository's pinned upstream checkouts and Node toolchain; do not
download new sources per session. The fixtures below were generated at the
baseline pins; see [porting and parity](porting-parity.md) for the current
pins.

- Fixture baseline: `zigbee-herdsman` v11.2.0 (`c1a54e3d`) and
  `zigbee2mqtt` 2.14.3 (`3c841fdf`).
- Toolchain: Node `v24.22.2` and `tsx 4.23.15` via `/config/.local/bin`.
- Implemented `tools/oracle/packages/ota.mjs`, registered in
  `tools/oracle/run.mjs`; generators:
  `tools/oracle/generate-ota.mjs` and
  `tools/oracle/generate-ota-mqtt.mjs`.
- Committed fixtures:
  `crates/zigbee-apiarist/tests/fixtures/ota.json` (parser/matching/block)
  and `crates/z2m-rs/tests/fixtures/ota_payloads.json` (MQTT/HA).
- Rust gates: `crates/zigbee-apiarist/tests/differential_ota.rs`,
  `extension::ota_update::mqtt_and_state_payloads_match_pinned_node_oracle`,
  and the HA discovery test.
- Regenerate with:
  `tsx tools/oracle/generate-ota.mjs` and
  `tsx tools/oracle/generate-ota-mqtt.mjs`.
- `cargo test` reads only committed fixtures; Node is not required at test
  time.

Implemented oracle surfaces:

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

Evidence: `ota_nonblocking::long_fake_ota_keeps_reports_mqtt_http_and_jobs_moving`
runs a 40-block fake transfer while concurrently performing model/report
lookups, 40 real MQTT publishes through the in-process broker, 40 HTTP pings
and a blocking converter-like job. All complete while the OTA task is active;
the test uses bounded async delays and no lock across `.await`. RSS/VmPeak
measurement on Routerich remains part of HIL, not OFFLINE PASS.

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
- The fake ZNP flow is transport-level; real-device timing, recovery and
  firmware acceptance still require HIL.
- Porting all 79+32 upstream cases is not required; the mapping matrix in
  section 5 records covered, equivalent, not-applicable and limited cases.

## 9. Result

This document is the single status source for OTA.

- **OFFLINE PASS** is recorded: O1–O6 implementation, the matrix in section
  8.2, committed Node-oracle differential fixtures, fake-ZNP flow,
  fault/restart tests and non-blocking evidence pass.
- **HIL BLOCKED — NO VERIFIED OTA DEVICE** remains the hardware status.
- **LIVE PASS** and **PRODUCTION OTA GO** are not granted; they require a
  dedicated OTA-capable device, an explicitly authorized window and a separate
  decision.
- Production remains unchanged; `advanced.enable_ota` is not enabled and no
  OTA command was sent to a real device.

Next work is hardware acceptance only: a dedicated device, an authorized
window, backup/rollback and the recorded measurements described in section
8.4 and the HIL plan.
