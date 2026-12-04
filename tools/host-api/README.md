# Converter host API scanner

`scan.mjs` parses the packaged `zigbee-herdsman-converters` JavaScript and
records device/endpoint method calls and property reads. It compares them with
`inventory.json`, the QuickJS shim and transport surface.

```sh
node tools/host-api/scan.mjs --out target/host-api-coverage.json \
  --md target/host-api-coverage.md
node tools/host-api/scan.mjs --check tools/host-api/baseline.json
```

`baseline.json` contains known-missing entries. `--check` fails when the
catalog starts using a missing member that is not in the baseline, so coverage
cannot regress silently. Update the baseline only after triaging the new entry.

`differential.sh` replays the affected host families through the pinned Node
stack and the Rust dispatcher and requires a `MATCH` verdict:

```sh
sh tools/host-api/differential.sh
```

See [host API coverage](../../docs/host-api-coverage.md) for the plan, the
current report and the explicit `device.interview` decision.
