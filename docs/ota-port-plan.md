# OTA port plan

Status: **proposal, 2026-12-06. Not implemented.** External JS is tracked
separately in [the external JS port plan](external-js-port-plan.md).

This plan covers firmware OTA: the Zigbee OTA server in the Rust bridge, the
herdsman-equivalent device state machine, firmware index/image handling, MQTT
and Home Assistant API, and the required tests/HIL. It does not port external
JavaScript.

## 1. Current state (evidence)

| Piece | Current behavior | Gap |
|---|---|---|
| `definition.ota` / `otaExtraMetas()` | Parsed from converter definitions; `otaExtraMetas()` returns the object | Consumed only by HA update entity |
| ZCL `genOta` | Full cluster catalog generated from herdsman 11.2.0 | Verify every OTA command encode/decode used by the flow |
| Adapter `wait_for` | Z-Stack adapter has `wait_for` for matching incoming frames | Wire OTA waiters and cancellation |
| `Endpoint::command_response` | Implemented | Use for OTA responses |
| OTA settings | `ota.*` defaults exist (`update_check_interval`, `image_block_request_timeout`, `image_block_response_delay`, `default_maximum_data_size`, `disable_automatic_update_check`) | Wire into the OTA worker |
| HA update entity | Discovery/command topic already generated when `definition.ota` is present | State/command mapping and progress |
| OTA implementation | Absent | Everything below |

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

## 5. Test matrix

| Area | Upstream evidence | Rust target |
|---|---|---|
| Image/index | four OTA fixtures, helper tests | parser golden + Node differential |
| Device OTA | 79 `device-ota` cases | ported suite + fake ZNP |
| Extension/API | 32 `otaUpdate` cases | ported suite + MQTT fixtures |
| Live | — | dedicated-device HIL, authorized window |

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

## 7. Effort and order

- O1 image/index: 4–6 days.
- O2 transport/ZCL: 3–5 days.
- O3 state machine: 6–9 days.
- O4 bridge/API/HA: 4–6 days.
- O5 operations/safety: 2–3 days.
- O6 tests/differential/fake ZNP: 8–10 days.
- HIL/rollout: 3–5 days plus a separate hardware window.

Total: **33–38 developer-days (7–8 weeks)** for one engineer, including test
porting. Recommended order: O1 + fake ZNP first, then O3/O4, then HIL.

## 8. Open decisions

- Feature gate name/default and whether automatic checks are enabled before
  HIL.
- Image source policy: default zigbee-OTA index + local override; whether
  arbitrary operator URLs are allowed (upstream allows them).
- Which dedicated device/binary is available for HIL and the authorized
  window.
- Whether to port all 79 device OTA cases or map a documented subset with
  explicit gaps.
