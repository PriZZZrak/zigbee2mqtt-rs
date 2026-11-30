# Third-party notices and provenance

This inventory distinguishes source in `main`, offline test inputs and
distributed artifacts. The Rust port and repository-authored code are
Copyright (c) 2026 PriZZZrak and zigbee2mqtt-rs contributors and are
distributed under [GPL-3.0-only](LICENSE). The port is a modified work:
upstream TypeScript has been ported to Rust and integrated with the Rust
Zigbee stack and the embedded converter engine since November 2026.
Third-party material retains its existing terms and copyright notices.

## Rust bridge provenance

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
- **Direct ports from GPL-3.0 Zigbee2MQTT.** In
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

The Rust bridge is distributed as a combined work under GPL-3.0-only.
New OpenWrt binary packages have a package-specific Corresponding Source
archive alongside the binary in the feed.

## Components and distribution

| Component | Source and authors | Terms and boundary |
|---|---|---|
| zigbee-herdsman 11.2.0 | [Upstream pin](https://github.com/Koenkk/zigbee-herdsman/tree/c1a54e3d52858fa0055aeaf1cf74c3dac65e9811); Jack Wu, Simen Li, Hedy Wang, Koen Kanters and contributors | [MIT](licenses/zigbee-herdsman.MIT.txt). Used in Rust Zigbee ports, generated ZCL and ZNP data, offline fixtures and JS shipped in the bridge IPK. |
| zigbee-herdsman-converters 26.125.0 | [Upstream pin](https://github.com/Koenkk/zigbee-herdsman-converters/tree/c18c32d94c77f683fa768618d1fd32b348fdd7b9); Koen Kanters and contributors | [MIT](licenses/zigbee-herdsman-converters.MIT.txt). Shared Rust host ports and JS fragments, including Release modules and the legacy `gh-pages/herdsman-converters/latest/` mirror, retain upstream attribution. |
| quickjs-oxide 0.5.0 | [pocket-nexus/quickjs-oxide](https://github.com/pocket-nexus/quickjs-oxide) contributors | [MIT](licenses/quickjs-oxide.MIT.txt); the regexp crate also declares Unicode-3.0. See [engine notices](licenses/quickjs-oxide-NOTICE.txt). The engine is linked into the bridge. |
| Windfront 2.15.1 | Nerivec and contributors; [npm metadata](https://registry.npmjs.org/zigbee2mqtt-windfront/2.15.1), [exact source](https://github.com/Nerivec/zigbee2mqtt-windfront/tree/fbe6e2d7d508e23869efef86c71b2f3669c0022d) | GPL-3.0-or-later. The separate `zigbee2mqtt-windfront` IPK distributes `dist`; retain upstream license, bundled notices and corresponding source access. The older `zigbee2mqtt-frontend` reference checkout is also GPL-licensed and is not the packaged UI. |
| Node.js Zigbee2MQTT 2.14.3 and oracle inputs | Koen Kanters and contributors; [pinned source](https://github.com/Koenkk/zigbee2mqtt/tree/3c841fdfd66c92239921ef84fde8f039c64e1662) | GPL-3.0 for the upstream application. The oracle tools load upstream dependencies for isolated comparisons; Node.js and upstream app code are not bundled as a service in the bridge IPK. Upstream Node and packages retain their separate licenses. |
| External Lytko converter fixture | [`L101Ze_z2m.js`](tools/bench/fixtures/external/L101Ze_z2m.js), supplied for testing and added by `f7d629d` | No license grant found in the file or introducing commit. The project GPL grant does not cover it. Used by the golden corpus and Virtual Node; excluded from Git source exports and absent from the converter Releases and IPKs. The tracked fixture needs separate rights verification or replacement. |
| Other Rust and Node dependencies | [`Cargo.lock`](Cargo.lock), [CI npm lock](.github/ci/package-lock.json) and tool-specific manifests | Dependency licenses are separate. New bridge source bundles include the locked Rust dependencies with their original license and notice files. Windfront source bundles include its upstream sources, npm lock and the packaging recipe; the IPK preserves its upstream license and any bundled notices. |

Existing binary and converter assets keep their original bytes. The
[converter Release notes](https://github.com/PriZZZrak/zigbee2mqtt-rs/releases/tag/converter-vz2hc-26.125.0-zh-11.2.0-abi1)
and the [legacy Pages mirror](https://prizzzrak.github.io/zigbee2mqtt-rs/herdsman-converters/latest/LICENSE.txt)
carry the converter MIT notice. The signed feed's `0.0.1-hil1-r1` bridge IPK has no
license/notice directory; the Windfront 2.15.1 IPK has its upstream `LICENSE`
but no source pointer in the payload. See the [source links alongside the feed](https://prizzzrak.github.io/zigbee2mqtt-rs/feed/SOURCE.md).
Historical binaries have not been independently rebuilt from those source
revisions; these links do not certify every historical distribution.
