# Home Assistant discovery audit

> **Evidence baseline.** This document records the upstream pin in its header. Current pins are in [porting and parity](../porting-parity.md); re-run the differential after an upstream bump.

Scope: `lib/extension/homeassistant.ts` at zigbee2mqtt 2.14.3
(`3c841fdf`) vs `crates/z2m-rs/src/extension/homeassistant.rs`, plus the
Routerich Lytko/SZ-T04 discovery output.

## Findings fixed

| # | Finding | Fix |
|---|---|---|
| 1 | Numeric/binary sensors used `expose.name` as object id; multi-channel `_l1/_l2` collided and only one channel was registered | use `expose.name` + endpoint suffix (upstream `homeassistant.ts:1181-1277`) |
| 2 | Climate `local_temperature` sensor omitted the endpoint suffix | `local_temperature_l1/l2`, endpoint-qualified name (`homeassistant.ts:912-930`) |
| 3 | Climate calibration/PI-demand object ids, names and command prefixes omitted the endpoint | endpoint-qualified object id/name and `command_topic_prefix` (`homeassistant.ts:837-900`) |
| 4 | Enum/text/siren/numeric names and command prefixes omitted the endpoint | endpoint-qualified names, `command_topic_prefix` for select/button/text/siren |
| 5 | Binary switch `payload_on/off` serialized with JSON quotes (`"ON"`) | use the raw value text, matching `toString()` |
| 6 | Boolean binary exposes lacked the upstream truthiness `value_template` | emit `{% if value_json[property] %}true{% else %}false{% endif %}` |
| 7 | Text truncation template used invalid `default(,True)` / `truncate(..., , 0)` | valid Jinja defaults |
| 8 | Fan percentage command and siren tone templates used unquoted Jinja defaults | valid quoted defaults |
| 9 | Select had no `state_topic: false` for a SET-only enum | set state topic from STATE access (`homeassistant.ts:1341-1361`) |
| 10 | Converter cache lived under `/var/lib` (tmpfs) and vanished on reboot | persistent `/etc/zigbee2mqtt-rs/state` (service init) |
| 11 | Climate action template used bare Jinja keys (`idle:idle`), which resolves to undefined variables | quoted mapping (`'idle':'idle'`, `'heat':'heating'`) |
| 12 | Numeric bounds/steps serialized as `5.0` while upstream JavaScript emits `5` | canonicalise integral numbers in discovery payloads |
| 13 | `max_mireds`/`min_mireds` were omitted when a colour-temperature expose had no bounds | emit `null`, matching `Math.min(...[])`/`Math.max(...[])` |
| 14 | Bridge discovery used `0x<coordinator>` as the topic key and `bridge_*` object ids | encoded-base key, `zigbee2mqtt_bridge_*` object ids and `bridge_<ieee>_*` unique ids |
| 15 | Group discovery used `group_<id>` topics and `zigbee2mqtt_group_<id>` identifiers | encoded-base `<encoded>_<id>` topics and identifiers |
| 16 | Device removal re-resolved the already-removed entity, so retained discovery topics were never cleared | clear by `entity.ID` from `entity_removed`, matching `homeassistant.ts:1531-1540` |

## Verified on Routerich

- `zigbee2mqtt-rs 0.1.0-rc10-r1`, commit `5988558`, SHA-256
  `a8ce8e5beaf9e490c63bc149f0552d0925bfef525c5d3a7cb37031bfe620ed2d`.
- Live comparator after rc10: `MATCH`, 68/68 device discovery topics,
  0 missing, 0 mismatches, 0 unexpected extras.
- L101Ze.v2-TT: 37 retained discovery topics (35 entities plus
  linkquality/last_seen), including
  `sensor.local_temperature_l1/l2`, `current_l1/l2`, `power_l1/l2`,
  `energy_l1/l2`, `hysteresis_l1/l2`, `correction_l1/l2`,
  `fault_mask_l1/l2`, all fault binaries per channel, climate_l1/l2,
  sensor_type_l1/l2 and switch_recovery.
- L101Ze.v2: 21 topics; SZ-T04: 16 topics. SZ-T04 cache survives reboot.
- Binary switch payloads are now `payload_on:"ON"`, `payload_off:"OFF"`.
- Bridge discovery now publishes the upstream encoded key
  (`1221051039810110150109113116116_0x00124b0024c2d400`), the
  `zigbee2mqtt_bridge_*` object ids and `bridge_<ieee>_*` unique ids. The
  pre-rc10 `0x<coordinator>` retained topic was cleared after the upgrade.
- `cargo test -p z2m-rs --test homeassistant`: 62 passed, including the
  endpoint-suffix regression test and a full-payload golden test.

## Oracle and comparator

`tools/virtual-node/homeassistant-oracle.mjs` runs the pinned upstream
`HomeAssistant.discover()` against real converter definitions and raw expose
fixtures. It captures the final published payloads (object ids, unique ids,
device/origin, availability and every template), not just the intermediate
`getConfigs()` entries.

Two gates use it:

1. **Committed golden fixture.** `tools/virtual-node/fixtures/homeassistant-golden.json`
   describes a single-endpoint device plus the two-channel Lytko layout.
   `crates/z2m-rs/tests/fixtures/homeassistant-golden.json` is the upstream
   output; `cargo test -p z2m-rs --test homeassistant upstream_golden_payloads_match`
   compares every topic and the complete payload. Regenerate with
   `tools/virtual-node/homeassistant-gate.sh --update`, verify with `--check`.
2. **Live retained comparison.**
   `tools/virtual-node/homeassistant-gate.sh --live retained.txt` runs the
   oracle for the real Lytko/SZ-T04 fixture and compares it with a
   `mosquitto_sub -v -t 'homeassistant/#'` capture. Any missing topic, extra
   entity or field mismatch is a failure. `linkquality`/`last_seen` are the
   only known Rust-only extras.

The golden test found the action-template quoting, integral-number and
mireds differences; the live comparator flagged the same action templates on
rc9, and the upstream bridge/group topic tests exposed the encoded-key and id
differences. All are fixed and verified live in rc10.

## Endpoint routing (rc11)

Multi-endpoint discovery is only half of the contract: the command topic must
resolve back to the same endpoint. Upstream `definition.endpoint` is usually a
function (`endpoint: () => ({l1: 1, l2: 2})`), but the JS metadata serializer
copied it as a plain property. `JSON.stringify` drops functions, so the Rust
definition had no `l1`/`l2` map and every command to
`zigbee2mqtt/<device>/l1/set/...` was rejected with:

```text
Device 'Термостат спальная/детская' has no endpoint 'l1'
```

The metadata builder now calls `definition.endpoint(device)` before
serialisation. Regression coverage lives in
`crates/z2m-rs/tests/lazy_dispatch.rs`:
`external_endpoint_function_survives_metadata_preparation` uses a synthetic
external converter (public CI) and the local Lytko converter is also checked
for `l1=1, l2=2` and `button=3, l1=1`.

Verified on Routerich with `0.1.0-rc11-r1` (commit `163707e`, SHA-256
`536d9c1b161651d89e70fe9f903304013bc30a164855971c4fc410b23e949876`):

- no `/l1/set/...` command logs `has no endpoint 'l1'`;
- an idempotent `system_mode=off` write went to
  `0x1020bafffef50ee8/1` and `.../2` as
  `hvacThermostat.write({"systemMode":0})`;
- a `get` now reaches the converter, but the device read response arrives in
  roughly 8 s, after the 5 s host-operation bound. That is a separate
  diagnostic-read latency limit, not endpoint routing.

## Acceptance rule

A decoded device state or a successful `bridge/state=online` does **not** prove
Home Assistant parity. Acceptance requires the live comparator to return
`MATCH`, the golden test to pass, and an HA MQTT-integration reload/restart
followed by a check that the expected entities exist. Bridge and group
discovery are covered by exact-payload unit tests.

## Remaining limits

- Home Assistant may keep previously created entities in its registry after a
  discovery topic changes or is cleared; reload the MQTT integration and remove
  stale entities manually.
- The public CI cannot run the upstream oracle because it ships only the
  pinned `node_modules`, not the zigbee2mqtt `lib/` tree. The committed golden
  fixture makes the Rust test Node-free; refreshing the golden remains a local
  maintainer gate.
- Device triggers are covered by unit tests, not by the live per-device matrix.
- The local Lytko converter stays out of the public fixture/repo.
