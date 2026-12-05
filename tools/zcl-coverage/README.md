# ZCL catalog coverage scanner

Static check that the clusters, attributes, commands and data types passed by
the pinned converters to the host shims exist in the Rust ZCL catalog
(`crates/zigbee-apiarist/src/zspec/zcl/definition/clusters.json` plus the
`DataType` ids in `enums.rs`).

```sh
node tools/zcl-coverage/scan.mjs \
  --converters .upstream/zigbee2mqtt/node_modules/.pnpm/zigbee-herdsman-converters@26.125.0_supports-color@7.2.0/node_modules/zigbee-herdsman-converters/dist \
  --out target/zcl-coverage.json --md target/zcl-coverage.md

node tools/zcl-coverage/scan.mjs --check tools/zcl-coverage/baseline.json
```

CI runs the check against the locked upstream package after the host API
coverage gate.

## What is scanned

`dist/devices`, `dist/lib` and `dist/converters` are parsed with
`@babel/parser`. The scanner records only calls on likely endpoint/entity
receivers (`endpoint`, `entity`, `ep*`, `device.getEndpoint(...)`) and only
members passed at runtime:

- cluster: first argument of `read`, `write`, `command`, `commandResponse`,
  `bind`, `unbind`, `configureReporting`, `report`, `readReportingConfig`,
  `saveClusterAttributeKeyValue`, `supportsInputCluster`,
  `supportsOutputCluster`, `getCluster`, `addBinding`; third argument for
  `zclCommandBroadcast` and `defaultResponse` (with the command id as the
  respective other argument);
- attribute: attribute arrays/objects for `read`, `readReportingConfig`,
  `write`, `saveClusterAttributeKeyValue`;
- command: the command argument of `command`/`commandResponse`/`zclCommand`/
  `zclCommandBroadcast`/`defaultResponse`;
- data type: numeric `type` values inside write attribute objects.

String/numeric `const` identifiers in the same module are resolved. Arbitrary
strings, buffer writes and modern-extend helper configuration are ignored on
purpose; the host API scanner covers the helper surface.

Custom clusters registered with `addCustomCluster`/`deviceAddCustomCluster` are
collected globally, including their numeric cluster/attribute ids from the
inline definition. A member that is only reachable through such a registration
is reported under `custom`, not `missing`; the Rust host applies the same
definition through `addCustomCluster` (covered by
`crates/z2m-rs/tests/custom_cluster.rs` and the live Moes `commandTuyaAction`
path).

## Baseline

`baseline.json` lists six numeric manufacturer attributes that converters read
directly by id and that are not part of the static catalog
(`msSoilMoisture.514/515/518`, `genBinaryInput.257`,
`closuresWindowCovering.57344`, `genBinaryOutput.65286`). The transport accepts
numeric attribute ids; these are recorded as known gaps so the check can gate
new ones.

To accept a new gap, add it to `baseline.json` with a reason and examples only
after triage. Do not regenerate the baseline wholesale: the check fails on any
new missing member and reports stale entries separately.

## Current result (2026-12-06)

- 203 custom clusters registered at runtime.
- 0 missing clusters, 0 missing commands, 0 missing data types.
- 6 missing numeric manufacturer attributes (all baselined).
