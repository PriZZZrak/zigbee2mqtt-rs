# Third-party notices and provenance

This inventory distinguishes source in `main`, offline test inputs and
distributed artifacts. It does not grant a license for independently authored
project code or change the terms of any upstream material.

## Rust bridge: MIT decision pending

- **Fork history.** Chris Aumann's [chr4/zigbee2mqtt-rs](https://github.com/chr4/zigbee2mqtt-rs)
  declares MIT in `Cargo.toml` (`3cf96ad`) and in its README (`cc27162`).
  The archived Boa branch retains that ancestry. `main` started with a
  separate documentation-only root (`125a0f4`). No identical full-file Git
  blobs were found comparing the audited `main` (`57cd129`) with `3cf96ad`,
  `cc27162`, the fork-era `cacd80e` or archive tip `502601f`. This does not
  exclude ported snippets or modified reuse.
- **Confirmed GPL-3.0 copy.** The
  [Zigbee2MQTT settings schema](https://github.com/Koenkk/zigbee2mqtt/blob/3c841fdfd66c92239921ef84fde8f039c64e1662/lib/util/settings.schema.json)
  by Koen Kanters and contributors is byte-identical to
  [`settings.schema.json`](crates/z2m-rs/src/util/settings.schema.json)
  (introduced by `b807d07`; SHA-256
  `0ccecaa2d28e886e2d289948d950ac7b60790fb0712659b029e89c5820791249`).
  [`settings_schema.rs`](crates/z2m-rs/src/util/settings_schema.rs) embeds it
  in the bridge executable with `include_str!`. The [upstream GPL text](licenses/zigbee2mqtt.GPL-3.0.txt)
  applies to the copied material.
- **Direct ports requiring scope review.** In
  [`extension/bridge.rs`](crates/z2m-rs/src/extension/bridge.rs), commit
  `95afa58` ports logic from upstream
  [`lib/extension/bridge.ts`](https://github.com/Koenkk/zigbee2mqtt/blob/3c841fdfd66c92239921ef84fde8f039c64e1662/lib/extension/bridge.ts#L450-L507).
  For example, `change_entity_options` carries over the options filtering,
  cleanup keys, icon handling and update sequence from `changeEntityOptions`.
  [`util/settings.rs`](crates/z2m-rs/src/util/settings.rs) and
  [`util/settings_migration.rs`](crates/z2m-rs/src/util/settings_migration.rs)
  also identify Zigbee2MQTT as their source. To enumerate the other annotated
  production and test files, run
  `git grep -n '^// Original: .upstream/zigbee2mqtt/' -- '*.rs'`.
  Matching Zigbee wire formats, MQTT topics and other observable contracts
  alone is not evidence of source copying; the schema and source-guided
  ports are separate findings.

Do not label the workspace or bridge package MIT. Before publishing a new
bridge binary, resolve which portions can be licensed separately and the
terms and corresponding-source obligations for the combined distribution.
Options for the maintainers include distributing the affected work under
GPL-compatible terms, obtaining permission, or replacing GPL-derived
material with independently authored equivalents after review.

## Components and distribution

| Component | Source and authors | Terms and boundary |
|---|---|---|
| zigbee-herdsman 11.2.0 | [Upstream pin](https://github.com/Koenkk/zigbee-herdsman/tree/c1a54e3d52858fa0055aeaf1cf74c3dac65e9811); Jack Wu, Simen Li, Hedy Wang, Koen Kanters and contributors | [MIT](licenses/zigbee-herdsman.MIT.txt). Used in Rust Zigbee ports, generated ZCL and ZNP data, offline fixtures and JS shipped in the bridge IPK. |
| zigbee-herdsman-converters 26.125.0 | [Upstream pin](https://github.com/Koenkk/zigbee-herdsman-converters/tree/c18c32d94c77f683fa768618d1fd32b348fdd7b9); Koen Kanters and contributors | [MIT](licenses/zigbee-herdsman-converters.MIT.txt). Shared Rust host ports and JS fragments, including Release modules and the legacy `gh-pages/herdsman-converters/latest/` mirror, retain upstream attribution. |
| quickjs-oxide 0.5.0 | [pocket-nexus/quickjs-oxide](https://github.com/pocket-nexus/quickjs-oxide) contributors | [MIT](licenses/quickjs-oxide.MIT.txt); the regexp crate also declares Unicode-3.0. See [engine notices](licenses/quickjs-oxide-NOTICE.txt). The engine is linked into the bridge. |
| Windfront 2.15.1 | Nerivec and contributors; [npm metadata](https://registry.npmjs.org/zigbee2mqtt-windfront/2.15.1), [exact source](https://github.com/Nerivec/zigbee2mqtt-windfront/tree/fbe6e2d7d508e23869efef86c71b2f3669c0022d) | GPL-3.0-or-later. The separate `zigbee2mqtt-windfront` IPK distributes `dist`; retain upstream license, bundled notices and corresponding source access. The older `zigbee2mqtt-frontend` reference checkout is also GPL-licensed and is not the packaged UI. |
| Node.js Zigbee2MQTT 2.14.3 and oracle inputs | Koen Kanters and contributors; [pinned source](https://github.com/Koenkk/zigbee2mqtt/tree/3c841fdfd66c92239921ef84fde8f039c64e1662) | GPL-3.0 for the upstream application. The oracle tools load upstream dependencies for isolated comparisons; Node.js and upstream app code are not bundled as a service in the bridge IPK. Upstream Node and packages retain their separate licenses. |
| External Lytko converter fixture | [`L101Ze_z2m.js`](tools/bench/fixtures/external/L101Ze_z2m.js), supplied for testing and added by `f7d629d` | No license grant found in the file or introducing commit. Used by the golden corpus and Virtual Node; absent from the default converter artifacts/IPK. Do not relicense or package it without permission. |
| Other Rust and Node dependencies | [`Cargo.lock`](Cargo.lock), [CI npm lock](.github/ci/package-lock.json) and tool-specific manifests | Dependency licenses are separate. The target Cargo metadata includes MIT, Apache-2.0, BSD, ISC, Unicode and other terms; metadata is not a binary notice bundle. Propagate upstream attributions and generate dependency notices for the actual binary and bundled frontend dependency graph before declaring release compliance. |

The existing converter Release and legacy Pages files were not republished.
Future converter Releases carry the converter MIT text in the release notes
so the strict manifest and flat asset set remain unchanged. The legacy Pages
mirror lacks a colocated license in the audited tree; the current acquisition
path is the pinned Release. The signed feed's `0.0.1-hil1-r1` bridge IPK has no
license/notice directory; the Windfront 2.15.1 IPK has its upstream `LICENSE`
but no corresponding-source pointer in the payload. The existing packages
still need distribution review; a source-tree notice does not replace the
obligations for those binaries.
