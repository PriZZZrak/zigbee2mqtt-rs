---
name: ha-discovery
description: Check that zigbee2mqtt-rs's Home Assistant MQTT discovery is identical to zigbee2mqtt's by running zigbee2mqtt's own homeassistant extension on the same devices and groups, and regenerate the discovery fixtures (crates/api/src/homeassistant/fixtures/{devices,groups}_zigbee2mqtt.json). Use this whenever the test devices_match_zigbee2mqtt or groups_match_zigbee2mqtt fails, a fixture needs regenerating, Home Assistant discovery code (crates/api/src/homeassistant/) or device exposes change, or the user asks whether discovery configs, entity ids or unique ids match zigbee2mqtt, even if they don't say "fixture" or "harness".
---

# Compare Home Assistant discovery with zigbee2mqtt

zigbee2mqtt-rs publishes the same Home Assistant discovery configs as zigbee2mqtt 2.14.4, byte
for byte. Existing Home Assistant installations rely on this: entity ids, unique ids and device
identifiers must not change when switching. Do not trust a reading of the TypeScript for this.
Run zigbee2mqtt's own extension on the same input and compare.

The scripts in `scripts/` load zigbee2mqtt's `dist/extension/homeassistant.js` and stub what it
imports (settings, logger, MQTT, the zigbee layer and herdsman entities). The extension gets the
devices' exposes, endpoints and groups exactly as zigbee2mqtt-rs sees them, and the scripts record
what it publishes.

Get the extension first. This fetches the zigbee2mqtt package once (`npm pack`, no dependencies):

```sh
HA_JS="$(.claude/skills/ha-discovery/scripts/z2m-setup.sh)"
```

## The fixtures of `devices_match_zigbee2mqtt` and `groups_match_zigbee2mqtt`

The tests in `crates/api/src/homeassistant/tests/zigbee2mqtt.rs` run on every
`cargo nextest run --workspace`. They discover:
* devices: 20 real ones that together take the branches of the fan, climate, cover, lock, siren
  and text configs (the comment above each says which);
* groups: two lights with different color support, two endpoints of a multi gang switch, a cover,
  an empty group, and a group mixing a light and a cover.

They then compare every `homeassistant/` message, byte for byte as published, with zigbee2mqtt's
`stringify` (keys sorted) of its entry in
`crates/api/src/homeassistant/fixtures/{devices,groups}_zigbee2mqtt.json`. Those fixtures are
zigbee2mqtt's output for the same input. The scripts serialize with zigbee2mqtt's own
`dist/util/stringify.js`.

A branch no device takes yet gets a device in `devices_match_zigbee2mqtt`. Find one in the dump of
every definition (below). `fixture.js` doesn't run a definition's `meta.overrideHaDiscoveryPayload`,
so take one without it; `tests/hooks.rs` covers the hook.

Regenerate a fixture whenever its input changes legitimately, i.e. the test's devices or groups,
or the definitions or exposes of those devices:

```sh
# 1. write the tests' devices (exposes, endpoints) and groups; they are written before the
#    comparison, so this works even while a test fails
mkdir -p /tmp/ha-input
Z2M_HA_FIXTURE_INPUT=/tmp/ha-input cargo nextest run --no-fail-fast -p zigbee2mqtt-rs-api --lib tests::zigbee2mqtt

# 2. run zigbee2mqtt's extension on them, writing the fixtures
for name in devices groups; do
    node .claude/skills/ha-discovery/scripts/fixture.js "$HA_JS" /tmp/ha-input/$name.json \
        crates/api/src/homeassistant/fixtures/${name}_zigbee2mqtt.json
done

# 3. the tests must pass now
cargo nextest run -p zigbee2mqtt-rs-api --lib tests::zigbee2mqtt
```

Never regenerate the fixture to make a failing test pass after a change to the discovery code
itself. In that case the failure is the finding: the Rust code now differs from zigbee2mqtt.
Fix the code.

Read `git diff` of the fixture after regenerating it. Only the messages of the changed devices
should differ.

## Devices: every bundled definition

`dump_discovery_for_comparison` (ignored, its output is several MB) discovers one device of every
bundled definition. It writes their exposes and discovery messages:

`devices.js` gives zigbee2mqtt's extension each definition's `meta.overrideHaDiscoveryPayload`
from zigbee-herdsman-converters, so it needs `NODE_PATH` from the migrate-converter skill:

```sh
export NODE_PATH="$(.claude/skills/migrate-converter/scripts/hc-setup.sh)"
Z2M_HA_DUMP=/tmp/ours.json cargo nextest run -p zigbee2mqtt-rs-api --lib --run-ignored only dump_discovery_for_comparison
node .claude/skills/ha-discovery/scripts/devices.js "$HA_JS" /tmp/ours.json /tmp/z2m.json
python3 .claude/skills/ha-discovery/scripts/compare.py /tmp/ours.json /tmp/z2m.json | tail -1
```

The last line must read `<n> common topics, 0 differ` with a large `n` (over 20,000 for the
current registry). A count of 0 means the dump came out empty, so the comparison checked nothing.
Above the summary, the script lists the topics only one side has and every differing key.

Run the comparison again with other settings, passing them to both sides:
* Rust side: `Z2M_HA_DUMP_CONFIG='<configuration.yaml>'`. It replaces the dump's whole default
  configuration, so keep its other settings: `homeassistant: {legacy_action_sensor: true,
  experimental_event_entities: true}` plus `mqtt: {enabled: false}`, `availability: true` and
  `advanced: {last_seen: ISO_8601}`;
* node side: `Z2M_SETTINGS='<json merged into each settings section>'`.

For example `homeassistant: {legacy_action_sensor: true, experimental_event_entities: true}`.

`compare.py` compares parsed JSON. It doesn't see key order or number formatting; the
fixture tests do.

## The lookup tables

`crates/api/src/homeassistant/discovery/lookup.json` holds zigbee2mqtt's `*_DISCOVERY_LOOKUP`
tables (entity category, device class, icon, ... of an expose by name). Regenerate it on a
zigbee2mqtt version bump, then run both comparisons above:

```sh
node .claude/skills/ha-discovery/scripts/lookup.js "$HA_JS" crates/api/src/homeassistant/discovery/lookup.json
```

## When a harness lags behind

The stubs model what this version of the extension reads: `utils` helpers, `Device` / `Group`
fields and `zigbee` iterators. A newer zigbee2mqtt may read more and fail with a `TypeError` in
the harness. In that case extend the stub to match zigbee2mqtt's real implementation in
`dist/model/` or `dist/util/utils.js` of the same package. Don't change the extension.
