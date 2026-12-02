# Home Assistant discovery audit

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

## Verified on Routerich

- `zigbee2mqtt-rs 0.1.0-rc8-r1`, commit `d0dc639`.
- L101Ze.v2-TT: 37 retained discovery topics, including
  `sensor.local_temperature_l1/l2`, `current_l1/l2`, `power_l1/l2`,
  `energy_l1/l2`, `hysteresis_l1/l2`, `correction_l1/l2`,
  `fault_mask_l1/l2`, all fault binaries per channel, climate_l1/l2,
  sensor_type_l1/l2 and switch_recovery.
- L101Ze.v2 and SZ-T04 discovery still present; SZ-T04 cache survives reboot.
- Binary switch payloads are now `payload_on:"ON"`, `payload_off:"OFF"`.
- `cargo test -p z2m-rs --test homeassistant`: 60 passed, including a new
  endpoint-suffix regression test.

## Oracle and comparator

`tools/virtual-node/homeassistant-oracle.mjs` runs the pinned upstream
`HomeAssistant.getConfigs()` against real definitions (including the local
Lytko external converter). `homeassistant-compare.mjs` compares those entries
with retained Rust discovery topics and reports missing/mismatched
`type/object_id/name/command_topic/state_topic/templates`.

The comparator found the remaining writable-number `entity_category`
difference (`config` vs `diagnostic`), fixed in rc9. With rc9 the Lytko/SZ-T04
comparison is expected to be `MATCH`; `last_seen`/`linkquality` are reported as
known Rust-only extras.

## Remaining limits

- No full Node-vs-Rust HA payload differential oracle exists; the audit is a
  source comparison plus the Rust test suite and live retained topics.
- Home Assistant may keep previously created entities in its registry after
  the topic was cleared; reload the MQTT integration/remove stale entities.
- Device triggers/bridge entities/group discovery are covered by unit tests but
  not by a per-device live matrix.
