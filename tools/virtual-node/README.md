# Virtual Node oracle and real-error differential

The oracle runs the **pinned upstream Zigbee2MQTT converter stack** against a
recorded trace. It is not a second bridge and not a reimplementation:

- `zigbee2mqtt 2.14.3` (`3c841fdf…`), `zigbee-herdsman 11.2.0`,
  `zigbee-herdsman-converters 26.125.0`;
- the user's external Lytko converter, when supplied locally
  (`tools/bench/fixtures/external/L101Ze_z2m.js`, ignored by Git);
- `tools/bench/mocks.mjs` replaces only the Zigbee host boundary.

It never opens a serial port, never sends Zigbee commands, never connects to
production MQTT or Home Assistant and never publishes discovery.

Replay runs locally: the CI workflow that exercised this fixture is archived
([observability workflow](../../docs/archive/observability-workflow.yml)), and
the release workflow replays `host-api-families.json` only. To replay Lytko
cases, provide your local copy with `--external` (or `EXTERNAL_CONVERTER`
for `differential.sh` and `selftest.sh`). Package-only fixtures do not need
an external converter.

## Home Assistant discovery

`homeassistant-oracle.mjs` runs the pinned upstream
`HomeAssistant.discover()` against converter definitions or raw expose
fixtures and captures the final MQTT discovery payloads. It does not start
MQTT, a coordinator, Home Assistant or a serial port.

- `homeassistant-gate.sh --update` regenerates the committed golden fixture;
  `--check` verifies it is current.
- `homeassistant-gate.sh` runs the Rust full-payload comparison.
- `homeassistant-gate.sh --live retained.txt` compares the real Lytko/SZ-T04
  fixture with retained discovery topics collected by
  `mosquitto_sub -v -t 'homeassistant/#'`.

The golden fixture includes both a single-endpoint entity set and the
two-channel Lytko `_l1/_l2` layout, so multi-endpoint regressions fail the
normal Rust test suite.

`ha-action-oracle.mjs` records the upstream sequence for a button action:
initial discovery, then for each action the `device_automation/<ieee>/
action_<value>/config` trigger and the `zigbee2mqtt/<ieee>/action` publish.
The ZT-B-EU1 fixture reproduces the Moes `action_single/double/hold` path:

```sh
tsx --tsconfig .upstream/zigbee2mqtt/tsconfig.json \
  tools/virtual-node/ha-action-oracle.mjs \
  --definition tools/virtual-node/fixtures/ha-action-zt-beu1.json \
  --out /tmp/ha-action.json
```

## Flow

1. User reports wrong behaviour.
2. Select the time window on the telemetry server:

   ```sh
   curl -H "Authorization: Bearer $TOKEN" \
     "https://logs.example/v1/events?session=$SESSION&from=$FROM&to=$TO"
   ```

3. Export the diagnostics package:

   ```sh
   Z2M_TELEMETRY_TOKEN=$TOKEN python3 tools/telemetry-server/export.py \
     --url https://logs.example/v1 --session "$SESSION" \
     --from "$FROM" --to "$TO" --out /tmp/incident.tar.gz
   tar -xzf /tmp/incident.tar.gz -C /tmp/incident
   ```

   `fixture.json` already contains definitions (`definition_identity`) and
   frames (`frame`, with `rawData` in extended/full mode).

4. One command for the Node replay, Rust replay and report:

   ```sh
   tools/virtual-node/differential.sh /tmp/incident/fixture.json /tmp/incident
   ```

   Or run the three tools separately as shown below.

5. Replay on the Virtual Node:

   ```sh
   node tools/virtual-node/run.mjs --fixture /tmp/incident/fixture.json \
     --out /tmp/incident/node.json
   ```

6. Replay the same fixture through the Rust converter dispatcher:

   ```sh
   cargo run -p z2m-rs --bin converter_differential -- \
     --fixture /tmp/incident/fixture.json \
     --artifact target/converter-artifact \
     --herdsman .upstream/zigbee2mqtt/node_modules/zigbee-herdsman \
     --external tools/bench/fixtures/external/L101Ze_z2m.js \
     --out /tmp/incident/rust.json
   ```

   `--artifact` is the artifact produced by
   `tools/artifact-generator/generate.js` (the same `index.z2idx1`/manifest/
   shared JS used by the package). The Rust replay uses the production
   `ConverterDispatcher` and `OfflineMockTransport`.

7. Produce the differential report:

   ```sh
   node tools/virtual-node/diff.mjs /tmp/incident/rust.json \
     /tmp/incident/node.json --out /tmp/incident/report.json
   ```

8. Add the failing case to `crates/z2m-rs/tests/` as a permanent regression
   fixture after the fix. Do not normalize away functional differences.

## Fixture shape

```json
{
  "format": "z2m-rs-differential/1",
  "cases": [
    {
      "id": "sz-t04-temperature",
      "kind": "fromZigbee",
      "whiteLabel": true,
      "definition": {"source": "package", "file": "nous.js", "index": 3, "model": "TS0601"},
      "device": {
        "ieeeAddr": "0xa4c13887bf43cc0f",
        "modelID": "TS0601",
        "manufacturerName": "_TZE200_locansqn",
        "manufacturerID": 4417,
        "type": "EndDevice",
        "endpoints": [{"id": 1, "inputClusters": [61184, 0], "outputClusters": []}]
      },
      "endpointId": 1,
      "msg": {"cluster": "manuSpecificTuya", "type": "commandDataReport", "data": {"dpValues": []}},
      "state": {},
      "options": {}
    }
  ]
}
```

`run.mjs` also accepts an exported telemetry `fixture.json` without `cases` and
derives `fromZigbee` cases from `definition_identity` + `frame` events.

## Verified run

On 2026-11-30 the fixture `fixtures/sz-t04-lytko.json` was replayed through
both sides with the pinned packages and the generated artifact:

| case | Node result | Rust result |
|---|---|---|
| `sz-t04-report` | temperature 25.4, humidity 33, battery 35 | identical; same `mcuSyncTime` host call |
| `lytko-l1-report` | local_temperature 28.87, setpoint 28, mode `off`, running `idle` | identical |
| `lytko-setpoint-set` | `{state:{occupied_heating_setpoint:28.5}}` + one `write` | identical |

`diff.mjs`: `MATCH`, 3 compared, 0 functional differences, 0 errors. The
fixture is a reconstruction of the saved HIL profile, not a new hardware run.

Export-chain check (2026-11-30):

- `converter_differential --trace` emitted 19 real recorder events
  (`definition_identity` ×3, `frame` ×3, `decoded`/`publish` ×3,
  `converter_call` ×3, host request/result ×2) for the same two devices;
- `tools/telemetry-server/export.py` packaged them; the Virtual Node replayed
  the exported `fixture.json` and the Rust replay consumed the same file;
- positive `diff.mjs`: `MATCH`, 2 replayable frames, 0 differences;
- negative check (`tools/virtual-node/selftest.sh`) intentionally changed
  `sz-t04-report.result.temperature` by +0.1 in the Node result:
  `DIFF`, difference at `sz-t04-report.result.temperature`.

Run:

```sh
tools/virtual-node/selftest.sh /tmp/z2m-selftest target/converter-artifact
```

## What is compared

- selected definition (`file`, `index`, `source`, model, vendor, white label);
- decoded state and direct `publish` payloads;
- ZCL host calls (`read`, `write`, `command`, `bind`, `configureReporting`) and
  their arguments;
- `configure` / `onEvent` / `toZigbee` outcomes;
- errors and timer scheduling (`setTimeout`/`setInterval` op + delay).

Normalized only: wall clock, elapsed timing, timer handles, transaction
sequence numbers. Everything else is exact. `diff.mjs` exits non-zero when any
functional difference remains.
