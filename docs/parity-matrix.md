# Parity matrix

Status is evidence-based. `PORTED` requires a ported upstream test **and** a
differential fixture or transcript. This file is a starting point, not a parity
claim.

The matrix was established for R1 at herdsman 11.2.0 / z2m 2.14.3. Current pins
are herdsman 11.3.0, z2m 2.14.4, converters 26.139.0 and Windfront 2.15.5;
0.1.2 added or updated the rows touched by the upstream bridge changes. Rows
still name their baseline evidence; `PARTIAL` and `HARDWARE_PENDING` gaps remain
as stated.

Full upstream `lib/` coverage table: `docs/lib-port-map.md`.

## Status vocabulary

| Status | Meaning |
|---|---|
| `PORTED` | implementation ported **and** the upstream cases assert it in Rust |
| `DIFFERENTIAL_PENDING` | implementation + Rust tests exist, Node differential/transcript missing |
| `PARTIAL` | implementation ported, documented gaps remain |
| `HIL_ONLY` | only a hardware run proves the surface |
| `HARDWARE_PENDING` | needs a hardware run |
| `OMITTED` | approved scope exclusion (AGENTS) |

Counts are documentation, not a coverage metric: see
`docs/evidence/test-coverage-audit.md` and `tools/docs/check-parity-maps.mjs` (verifies
upstream case counts, test-symbol references, map sums and doc links).

| Surface | Upstream | Status | Evidence / gap |
|---|---|---|---|
| UNPI frame encode/decode + FCS | `adapter/z-stack/unpi/frame.ts` | PORTED | unit tests + `differential_frame` fixtures |
| Adapter transport (serial/TCP) | `adapter/transport.ts` | PORTED | serial HIL on Dongle Plus, PTY unit tests and TCP loopback transcript (`differential_transport`) |
| ZNP framing + request/waitress | `adapter/z-stack/znp/znp.ts` | PORTED | PTY transcript: SREQ/SRSP status, AREQ by transid, ZDO AREQ by eui64, received stream, timeouts (`differential_znp`) |
| ZNP bootloader skip | `znp.ts:117` | PARTIAL | ping + CC2530/CC2531 magic-byte path covered by PTY transcript; CC2652 DTR/RTS path needs serial hardware |
| `zStackAdapter` | `adapter/z-stack/adapter/zStackAdapter.ts` | PORTED | start/stop/queue/ZDO/events/ZCL endpoint+group+broadcast+chunked incomingMsgExt/interPAN/network-params/backup/waitFor/endDeviceAnnce debounce; endpoint 239 Shelly profile fixed; PTY chunk test + HIL |
| Adapter manager | `adapter/z-stack/adapter/manager.ts` | PORTED | startup HIL `Resumed`; PTY tests cover `startup`/`restoreBackup`/`startCommissioning` strategy selection; destructive HIL validated once (2026-11-10) — **re-run forbidden** (AGENTS §3.11) |
| Adapter NV memory | `adapter-nv-memory.ts` | PORTED | wire transcript + HIL `init` |
| Adapter backup | `adapter-backup.ts` | PORTED | `createBackup` matched router backup; `restoreBackup` validated once (2026-11-10) — **re-run forbidden** (AGENTS §3.11) |
| Adapter discovery (`findAllDevices`, mDNS, TCP paths) | `test/adapter/adapter.test.ts` | PORTED | `tests/adapter_base_suite.rs` (10 tests): adapter detection table (deconz/zstack/zboss/zigate/ember/ZBT-2/SkyConnect/ZWA-2), Windows CP210x, pnpId names, sorting, serial/mDNS errors, mDNS `tcp://` services, TCP IPv4/IPv6/hostname/invalid; `docs/evidence/adapter-test-parity.md` maps all 52 cases (the `Adapter.create` factory branches are listed as not ported) |
| Z-Stack structs | `adapter/z-stack/structs/*` | PORTED | buffer-backed Struct/Table + `differential_structs` fixtures |
| Z-Stack constants | `adapter/z-stack/constants/*` | PORTED | generated from upstream + `differential_constants`/`generated_constants` |
| ZNP MT command catalog | `znp/definition.ts` | PORTED | generated 241 commands + `differential_definition` |
| Buffalo primitives | `buffalo/buffalo.ts` | PORTED | unit tests + `differential_buffalo` fixtures |
| BuffaloZnp | `znp/buffaloZnp.ts` | PORTED | `differential_buffalo_znp` fixtures |
| ZpiObject | `znp/zpiObject.ts` | PORTED | `differential_zpi_object` fixtures |
| ZCL codecs (Buffalo/Foundation/Frame/Utils) | `zspec/zcl/*` | PORTED | `differential_zcl` fixtures for lookup/header/commands; generated catalog covers all 129 upstream clusters, attributes, commands and parameter conditions; `Arc<ClusterInner>` handles + startup warmup keep lookups cheap (router measurements in `docs/evidence/zcl-catalog-performance.md`) |
| ZDO codecs | `zspec/zdo/*` | PORTED | full response catalog incl. status-only responses, non-success short-buffer guard, unknown-cluster panic parity |
| `controller/database.ts` | `controller/database.ts` | PORTED | CRUD/order/clear semantics + reload/corruption tests |
| Controller helpers (request/queue/install codes/zclFrameConverter/zclTSN) | `controller/helpers/*` | PORTED | upstream request-queue semantics, full install-code vectors, converter tests |
| `controller/touchlink.ts` | `controller/touchlink.ts` | PORTED | scan/identify/factory-reset frames + lock/restore tests |
| Controller Entity / ZigbeeEntity + ControllerAdapter boundary | `controller/model/entity.ts`, `zigbeeEntity.ts` | PORTED | injection roundtrip + trait-object test |
| Controller models (Device/Endpoint/Group) | `controller/model/{device,endpoint,group}.ts` | DIFFERENTIAL_PENDING | CRUD/registries, ZCL read/write/command/report/config-reporting, interview, `onZclData`, binds, groups, DB round-trip; `test/device.test.ts` ported 19/19 in `tests/device_suite.rs` (`docs/evidence/device-test-parity.md`), which found and fixed two default-response bugs; Node state/event transcript still missing (CP-08) (caller direction was overwritten; non-SUCCESS status dropped when `disableDefaultResponse` was set). OTA methods are ported offline (see the OTA row); per-device HA discovery is outside the initial R1 surface |
| Device OTA methods (`checkOta`/`updateOta`/`abortOta`/`scheduleOta`/`unscheduleOta`/`findMatchingOtaImage`/`#waitForOtaCommand`/`#notifyOta`) | `controller/model/device.ts:1495-1899` | PARTIAL | Methods and `OtaSession` ported; fake-adapter tests cover repeated blocks, multiple pages, final short block, abort, timeout and link loss; fake-ZNP wire flow (`adapter_zstack_suite::ota_full_flow_over_fake_znp`) covers query → notify → block/page → upgrade end → late request → announce route discovery; Node parser/matching/block differential in `differential_ota.rs`. Remaining gap is HIL/live acceptance, not offline behavior |
| ZCL cluster catalog | `zspec/zcl/definition/cluster.ts` | PORTED | generated `definition/clusters.json` from upstream v11.2.0: all 129 clusters with attributes, commands, responses, defaults, limits and conditions; `differential_zcl::zcl_catalog_covers_all_upstream_clusters` checks every entry by name and ID |
| `controller.test.ts` | `test/controller.test.ts` | PORTED | 326 upstream `it` cases are tracked in `docs/evidence/controller-test-parity.md`: 311 mapped 1:1 plus the default-response rows; rows 317-326 are `PENDING` (attribute-name resolution and the clock-injected 8 s retransmit case). Suite `tests/controller_suite.rs` has 219 tests. Request-queue cases use the public queue/test-support accessors; the rxOnCap case assembles the spec-valid commissioning frame bytes because upstream mocks `Frame.fromBuffer` (no GPD 0xe0 writer). |
| `controller/events.ts` | `controller/events.ts` | PORTED | typed payloads + `ControllerEvent` enum |
| `controller/controller.ts` | `controller/controller.ts` | PORTED | options validation, start/stop, adapter event pump, permit-join/timers, backup/database-save, `sendRaw`, install codes, ZDO/ZCL routing, unknown-device identification, Xiaomi re-transmit handling, green power device creation/removal, message/lastSeen events; runtime adapter boundary `ControllerRuntimeAdapter`; per-device event forwarding; `ZclStatusError` -> `defaultResponse`; 22 controller tests ported from controller.test.ts (ZCL report/default-rsp status/raw data, unknown cluster raw data, default-response disabled/broadcast/headerless, Xiaomi re-transmit, unknown-device identification + de-dupe, ZDO network/announce/no-op, sendRaw ZDO/group/broadcast/endpoint/custom cluster/inter-PAN, permitJoin, green power join/decommission/invalid/IEEE/response/channel-request edge cases) |
| `controller/index.ts` | `controller/index.ts` | PORTED | re-exports `Controller` |
| Z-Stack controller runtime wrapper | `adapter/z-stack/adapter/zStackAdapter.ts` (controller surface) | PORTED | `ZStackRuntimeAdapter` implements `ControllerRuntimeAdapter` (model/green power/touchlink/runtime) and forwards broadcast adapter events; event-mapping test. Scripted PTY coordinator runs `ZStackAdapter.start` + `Controller.start/stop` with captured UNPI frames |
| Wire differential (no hardware) | `adapter/z-stack/*` + `controller/model/endpoint.ts` path | PORTED | `tests/wire_capture.rs`: scripted TCP coordinator records bytes to file; `ZStackAdapter` broadcast/group/permitJoin/interPAN/retry/ZDO and `Endpoint` command paths match upstream `ZpiObject.createRequest` goldens. `Controller.start/stop` transcript is byte-for-byte identical to the upstream Node run; ZCL incoming responses match by TSN (`tools/oracle/wire_controller.mjs`, 38 frames, `tests/fixtures/controller_start_wire.hex`); see `docs/evidence/wire-differential.md` |
| `adapter/z-stack/adapter.test.ts` | `test/adapter/z-stack/adapter.test.ts` | PORTED | `tests/adapter_zstack_suite.rs`: serial-wire ZNP mock mirroring `ZnpRequestMockBuilder`, upstream NV fixtures (1.2/3.0.x/3.x.0, aligned/unaligned/extended), upstream backup JSON; 131 tests cover commissioning, restore/create/legacy backup failures, diagnostics, LED/power, permit join, ZCL send/retry/route-discovery/timeout, groups/broadcast/inter-PAN, incoming messages + chunked `dataRetrieve`, device events, `waitFor` and all ZDO payload cases. See `docs/evidence/wire-differential.md`; per-case mapping (131 upstream cases / 131 Rust tests; six 11.3.0 additions pending 1:1 mapping) in `docs/evidence/zstack-adapter-test-parity.md` |
| ZCL frame/codec tests | `test/zcl.test.ts`, `test/zspec/zcl/utils.test.ts` | PORTED | `tests/zcl_test.rs`: 147 real tests with exact upstream vectors, covering all 230 upstream cases (191 single `it` + 39 `it.each` rows; per-case mapping in `docs/evidence/zcl-test-parity.md`); no tautological/placeholder assertions. `tests/zspec/zcl/utils_test.rs` (54 tests: processAttributeWrite/PreRead/PostRead, parameter write/read, defaults/restrictions for both attribute and parameter variants), `tests/zcl_cluster_roundtrip.rs` (every catalog cluster serializes/parses a command and read frame) |
| `controller/greenPower.ts` | `controller/greenPower.ts` | PORTED | pairing/commissioning option codecs, security-key encryption, notification decryption/re-parse, commissioning/decommissioning/channel-request handling, `permitJoin`, `deviceJoined`/`deviceLeave`; upstream unit cases ported (option vectors, GPP/MIC omission, FULLENCR decrypt, MOES commissioning vector) |
| `controller/helpers/ota.ts` | `controller/helpers/ota.rs` | PARTIAL | Header/sub-element/image parser, file-backed range reads, pure-Rust SHA-512, index parsing/matching, block payload and manufacturer quirks; pinned Node differential (`differential_ota.rs`) covers all four fixtures, matching/availability and block quirks; fault/bounds tests cover malformed/oversize. HTTP/index fetch and storage live in `z2m-rs/src/extension/ota_update.rs`. Remaining gap is hardware acceptance |
| Green Power | `controller/greenPower.ts` | PORTED | see row above |
| GPD frame codec (`GPD_FRAME` read/write) | `zspec/zcl/buffaloZcl.ts` | PORTED | commissioning/channel/custom writes, commissioning/channel/attribute-report/read-rsp parses with `payloadSize` positioning |
| MQTT transport | `lib/mqtt.ts` | PORTED | `rumqttc-v4-next` (aliased `rumqttc`, no ring/aws-lc) with `mqtt://` and `mqtts://` (rustls + rustls-rustcrypto, `reject_unauthorized`/ca/cert/key), retained/QoS1-2, self-publish skip, unsubscribe, live `queued`; TLS exercised against a local aedes TLS broker (`docs/evidence/mqtt-broker-differential.md`); `server` accepts an omitted port (1883/8883 defaults, mqtt.js parity) and `mqtt.maximum_packet_size` bounds the incoming direction only (outgoing uses the protocol maximum, matching mqtt.js) |
| MQTT bridge + `bridge/request/*` | `zigbee2mqtt/lib/mqtt.ts`, `extension/*` | PORTED | bridge extension: state/info/devices/groups/definitions/logging, request dispatch, events; see the per-extension rows below |
| Home Assistant discovery | `extension/homeassistant.ts` | PORTED | see the Home Assistant row below |
| Frontend / Windfront protocol | `extension/frontend.ts` | PORTED | WebSocket protocol/API; static Windfront assets served from the separate `zigbee2mqtt-windfront` opkg package (`ZIGBEE2MQTT_FRONTEND_ASSETS`, base_url, SPA fallback, hashed-asset caching, version check) |
| Storage (`database.db`, `state.json`, config) | `controller/database.ts`, `lib/state.ts`, `util/settings.ts` | PORTED | database + settings validated against router data; `settings.apply`/`reRead`/`write` (I/O errors propagate, split files, migrations on read), the Ajv schema subset and `state.ts` (`lib/state.rs` port), publish/receive and controller are PORTED; deterministic write-failure tests in `crates/z2m-rs/tests/persistence_errors.rs`; bridge extension PORTED. **Format parity:** the device DB writer now omits absent fields, keeps upstream bind/reporting shapes and JS number formatting (`crates/zigbee-apiarist/tests/database_roundtrip.rs`, Node golden); `yaml_dump` reproduces `js-yaml.dump` bytes for config (`crates/z2m-rs/tests/yaml_dump.rs`). HIL: `docs/hil/2026-11-19-db-format-parity.md` (canonical DB unchanged through a Rust run, Node rewrite identical, config rename/revert restores the exact Node bytes). |
| z2m entity model (`Device`/`Group`, no converters) | `lib/model/device.ts`, `lib/model/group.ts` | PARTIAL | definition-independent surface ported (`ID`, `name`, `options`, `ensureInSettings`, endpoint lookup, group members); definition resolution via the shared converter host, exposes are out of R1 |
| Converter host (no database) | `zigbee-herdsman-converters` shared modules | PARTIAL | `access`, `Expose`/`Exposes`, `Definition`, separate crate `crates/zigbee-converters`; only the converter surface required by zigbee2mqtt is ported, not the whole package; registry with `findByDevice`/fingerprint/white-label/external registration and callable `fromZigbee`/`toZigbee` interfaces; empty registry → upstream not-found fallback; `generateDefinition` pending; registry wired into device definition resolution |
| Bridge Zigbee layer | `lib/zigbee.ts` | PARTIAL | start/stop, Z-Stack adapter wiring, permits, pass/block lists, device/group lookups, entity resolution, controller-event forwarding (message/join/interview/leave/last-seen/announce), `resolveDefinition` via the converter host; touchlink is out of R1 |
| Receive extension | `lib/extension/receive.ts` | PORTED | definition-less fallback, matching fromZigbee converters, ignored clusters, last-seen fallback, debounce (flush-on-conflict, ignore list), throttle, elapsed, cache updates, PublishEntityState suppression, converter errors, postProcessConvertedFromZigbeeMessage calibration/precision |
| Publish extension | `lib/extension/publish.ts` | PORTED | get/set topic parsing, JSON/state payloads, HA duplicate-state suppression, converter matching (key/endpoints), optimistic state + filtered_optimistic, membersState (group meta + member publishing), set/get dispatch, scene-change event, unsupported-device fallback |
| Controller lifecycle | `lib/controller.ts` | PORTED | extension construction (OnEvent/Bridge/Publish/Receive/Configure/NetworkMap/Groups/Bind/Availability/Health + conditional HomeAssistant/Frontend), start/stop, MQTT connect, cached-state replay, last-seen publishing, enable/disable runtime switches, restart/exit callbacks, onboarding clear, publishEntityState pipeline |
| Extension base | `lib/extension/extension.ts` | PORTED | shared `ExtensionContext` (zigbee/mqtt/state/publishEntityState/eventBus/logger/enableDisable/restart/addExtension), async `start`/`stop(self: Arc<Self>)`, listener removal on stop, `adjustMessageBeforePublish` |
| Availability | `lib/extension/availability.ts` | PORTED | enabled/per-device overrides, active/passive timeouts, per-device timeout/jitter/backoff/pause_on_backoff_gt, timers, ping queue with retries and backoff, availability publish (retain qos1) with dedupe, reconnect state retrieval (state/brightness/color), rename/remove/leave/announce/lastSeen/group-members events, irreversible stop |
| Bind | `lib/extension/bind.ts` | PORTED | bind/unbind/binds/clear requests (validation, default_bind_group, endpoint/group/group-id targets), cluster candidate matching, responses and logs; setupReporting with color-capability conditions; disableUnnecessaryReportings; group-members reporting setup; POLL_ON_MESSAGE polling with manufacturer filters and debounce |
| Bridge | `lib/extension/bridge.ts` | PORTED | full request dispatch except the explicitly approved OMITTED handlers (touchlink/scan, touchlink/identify, touchlink/factory_reset, device/generate_external_definition, action), retained bridge/info|devices|groups|definitions, backup ZIP, reporting, rename/remove/interview/options, logging transport, bridge events; bridge/info.os.node_version reports rustc X.Y.Z (no Node runtime) |
| Configure | `lib/extension/configure.ts` | PORTED | startup router pass (10s spacing), deviceJoined/interview/lastSeenChanged/reconfigure/MQTT request triggers, force path, `meta.configured` versioning, 3-attempt limit, in-flight guard, response payloads, exposes/devices event |
| Frontend (protocol/API) | `lib/extension/frontend.ts` | PORTED | WebSocket server (path, auth token, retained/device-state replay, inbound topic dispatch, entity-state/published broadcast, offline on stop, 404 for non-API paths); TLS via pure-Rust rustls + RustCrypto provider; static Windfront assets served from the separate `zigbee2mqtt-windfront` opkg package (`ZIGBEE2MQTT_FRONTEND_ASSETS`, base_url, SPA fallback, hashed-asset caching, version check; see `docs/openwrt-packaging.md`) |
| Groups | `lib/extension/groups.ts` | PORTED | state-change optimistic fan-out (device↔group, dedupe, off_state/all-members checks, endpoint suffixes), MQTT group/members add/remove/remove_all with validation, endpoint operations, responses, GroupMembersChanged payloads |
| Health | `lib/extension/health.ts` | PORTED | interval timer, `bridge/health` payload (OS load/memory, process uptime/rss, mqtt connected/queued + published/received, per-device messages/mps/leave/nwk changes), `reset_on_check`, retain+qos1; `mqtt.queued` is a real in-flight publish counter |
| Home Assistant | `lib/extension/homeassistant.ts` | PORTED | discovery infrastructure (retained configs, dedupe, cleanup handler, availability, device payload, ids, retain cleanup on remove/rename, status republish, scenes/last_seen/OTA, group expose aggregation + member unique ids, events), all expose types (numeric/binary/enum/switch/light/lock/cover/fan/climate/text/composite/list/event), full bridge entity set, device_automation triggers + action republish, overrideHaDiscoveryPayload and per-object filtering, regex action templates |
| Network map | `lib/extension/networkMap.ts` | PORTED | networkmap request, raw/graphviz/plantuml renderers (colors, escaping, relative last-seen, routes), LQI+routing-table scan with retry and 1s spacing, node/link topology incl. disabled/GreenPower filtering and Xiaomi 0-EUI64 fallback |
| OnEvent | `lib/extension/onEvent.ts` | PORTED | start/stop, deviceJoined/leave/announce/interview/networkAddressChanged/optionsChanged events, `startCalled` gating, disabled devices skipped; global vendor Legrand hook out of the minimal converter surface |
| Logger transports | `lib/util/logger.ts` | PORTED | console/file transports with `[timestamp] level: message` lines, winston/fecha `timestamp_format` tokens, namespaced levels, debug-namespace ignore, MQTT log transport (bridge extension), syslog over udp/tcp/unix (RFC 5424) |
| Onboarding | `lib/util/onboarding.ts` | PORTED | data-dir preparation, `onboard()` gate, `/data`/`/submit`/`/submit-zip` handlers, failure page, ZIP extraction with traversal guards and the server loops in `util::onboarding`; `test/onboarding.test.ts` ported (28/29 cases in `tests/onboarding.rs`, `docs/evidence/onboarding-test-parity.md`), which added minimal-defaults creation, read-time migrations and truncated-body rejection; the `settings.write` I/O-error case is a documented deviation |
| Extension test oracle (upstream vitest) | `test/extensions/*` | PORTED | all 15 upstream files pass on the pinned checkout: 598/598 (HA duplicate-mapping needs the upstream-intended >5s timeout); per-file mapping and residual per-case gaps in `docs/evidence/extension-test-parity.md` |
| External JS converters/extensions | `lib/extension/external*.ts` | PARTIAL | multiple trusted `.js`/`.cjs` converters from `external_converters/` load deterministically, with upstream external/addExternalDefinition precedence, transactional MQTT save/remove, hot reload with registry rollback, startup quarantine and Node precedence differential; `.mjs`/ESM is explicitly rejected. External extension modules remain unsupported with an explicit error and the host API is not widened |
| OTA update | `lib/extension/otaUpdate.ts` | PARTIAL | `z2m-rs/src/extension/ota_update.rs`: gated `advanced.enable_ota=false` default, MQTT check/update/schedule/unschedule + abort/downgrade, state/progress, automatic check interval, re-interview, streaming firmware download, retention/free-space/atomic storage, bounded concurrency; committed MQTT/HA payload goldens from pinned 2.14.3, paused-clock announce timeout, restart cleanup and non-blocking MQTT/HTTP/model/job test. Remaining gap is HIL/live acceptance |
| Controller publish pipeline | `lib/controller.ts` | PARTIAL | `publishEntityState` (cache_state, retain/qos/retention tracking, include_device_information, last_seen, linkquality, filtered_attributes, json/attribute outputs, PublishEntityState event) and `iteratePayloadAttributeOutput`; lifecycle/extensions wiring pending; MQTT v5 message-expiry is tracked but not sent (rumqttc built without v5) |
| Backup metadata (`toUnifiedBackup`/`fromUnifiedBackup`/`fromLegacyBackup`) | `utils/backup.ts` | PORTED | unified round-trip against the real router backup; legacy parser unit test |
| HIL (coordinator in container) | — | PORTED | Dongle Plus `10c4:ea60`, SYS version + NV init, see `docs/hil/2026-11-09-dongle-plus.md` |
| Upstream z2m oracle (container) | `zigbee2mqtt 2.14.3` | PORTED | resumed network, 3 devices, MQTT transcripts, see `docs/hil/2026-11-09-z2m-run.md` |
| HIL (router + Dongle-P) | — | PORTED | Routerich AX3000 + Dongle-P 2026-11-16: coordinator resumed (ZStack3x0, revision 20250321), backup written, 3 devices from the live database, MQTT `bridge/{state,info,devices,groups}` + `permit_join` round-trip, Windfront served on the frontend port; devices report "Not supported" (no converter DB, R1). Evidence: `docs/hil/2026-11-16-rust-port-startup.md`, `docs/hil/2026-11-17-crash-recovery.md`, `docs/hil/2026-11-17-packaged-service.md` (packaged install + reboot) |

## Controller model layer — status and remaining gaps

Ported in `crates/zigbee-apiarist/src/controller/model/{device,endpoint,group}.rs`
against zigbee-herdsman v11.2.0 (c1a54e3d), with the ZCL/ZDO prerequisites:
`Frame` stores owned `Cluster`/`Command` (custom clusters via
`create_with_definitions`), parameters carry owned conditions, and the catalog
now covers all 129 upstream ZCL clusters generated from v11.2.0.

Ownership model (AGENTS §3.4): upstream static maps translate to
`RwLock<HashMap<...>>` registries with short synchronous access; models resolve
each other through the registry (Endpoint stores the IEEE and calls
`Device::by_ieee_addr`), so no `Arc` cycle and no lock across `.await`.
`pendingRequests` is a `tokio::sync::Mutex<RequestQueue>`; upstream queues a
promise, so the port enqueues and awaits the response without holding the lock.

Known gaps (not parity claims):

- **OTA** is implemented offline (see the matrix rows above); live acceptance is
  **HIL BLOCKED — NO VERIFIED OTA DEVICE** and no production OTA claim is made.
- Model differential: `tools/oracle/model-transcript.mjs` runs the same
  Device/Endpoint/Group operations with the pinned herdsman model classes and
  the Rust example (`model_transcript.rs`) and compares the transcripts
  (`docs/fixtures/model-transcript.json`); 16 operations match, including
  duplicate-entity and invalid-group errors and membership ordering.
- `serde_json::Map` keeps keys sorted, so object-iteration order is normalised
  (array-index keys ascending first, like JavaScript; remaining keys sorted
  instead of insertion order). Decision: ZCL multi-attribute payload keys are
  attribute IDs (numeric, ordered ascending as upstream) or definition-resolved
  names, so the observable wire order is deterministic and matches; no caller
  relies on non-numeric insertion order.
- Green Power `removeFromNetwork` derives `srcID` from the exact EUI64 integer
  instead of the JavaScript double. Decision: exact u64 is kept (upstream's
  `Number` loses bits above 2^53 and can overflow the 32-bit writer); GP devices
  are outside R1 acceptance, and this is a documented, deliberate deviation.

## Controller orchestration — status and remaining gaps

Ported in `crates/zigbee-apiarist/src/controller/controller.rs` against
zigbee-herdsman v11.2.0 (c1a54e3d). The adapter is injected into `start()`
instead of being constructed from transport options; the full adapter surface
is the `ControllerRuntimeAdapter` trait (super-traits `ControllerAdapter`,
`GreenPowerAdapter`, `TouchlinkAdapter`). `ZStackRuntimeAdapter`
(`adapter/z_stack/runtime_adapter.rs`) implements that trait for the existing
Z-Stack adapter and forwards its broadcast events into the controller channel.

Known deviations:

- `AbortSignal` is expressed by dropping the start future. Rust futures are
  cancellable by drop, so no separate abort handle is needed; the upstream
  `throwIfAborted()` checkpoints are covered by not polling the future.
- The `zdoResponse` event carries `clusterId`/`response` through the adapter
  event channel instead of an `EventEmitter`; the controller dispatch behaviour
  and ordering are identical (single consumer loop).
- `Frame::try_from_buffer` converts codec panics into `FrameParseError`
  (`Status` for `ZclStatusError` cases, `Other` otherwise). `INVALID_FIELD`
  (0x85) and unknown command/global-command lookups (0x81) map to the upstream
  status, so `defaultResponse` is populated for those cases. With the full
  129-cluster catalog, unknown numeric cluster ids now map to
  `UNSUPPORTED_CLUSTER` (0xc3). Other parse failures remain non-status errors
  without a default response, matching upstream (only `ZclStatusError` sets
  `defaultResponse`).

### Extension adapter-class cases (52) — deterministic/hardware split (CP-07)

The `adapter` class in `docs/evidence/extension-test-cases.md` (52 of 598 upstream
extension cases: permit join, interview, install code, reporting, backup,
adapter-backed bind and ping timers) cannot be executed without a real
coordinator. Those rows are **HARDWARE_PENDING**: no run is claimed. Running
them needs an explicit redeploy of the Routerich AX3000 + Dongle-P test unit
coordinated with the user (AGENTS §1, §9); destructive commissioning stays
forbidden (§3.11).

Coordinator-only HIL smoke is recorded in `docs/hil/2026-11-16-rust-port-startup.md`; the remaining adapter rows are tracked in CP-07 of `docs/evidence/test-coverage-audit.md`.
Per AGENTS §1/§6 the test router currently runs the Node.js Zigbee2MQTT, so a
hardware run needs an explicit redeploy and user coordination; no destructive
operation or recommissioning was attempted.

OTA now has the pure-Rust SHA-512 and HTTPS path (`sha2` in
`zigbee-apiarist`, the existing rustls provider for retrieval). The remaining
ledger item is **live OTA HIL**: no verified OTA-capable device is paired and
no authorized hardware window exists.

## Remaining gaps (2026-12-11)

- Live OTA HIL: no verified OTA-capable device is paired and no authorized
  hardware window exists; OTA stays disabled in production.
- Full device-catalog, Home Assistant and Windfront parity is not exhaustively
  verified; the pinned converter catalog runs through the shared host.
- CC2531/Z-Stack 1.2 hardware acceptance and long-run HIL are not claimed.
- One trusted external converter module is supported; arbitrary external JS
  extensions remain unsupported.
