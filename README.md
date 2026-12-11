# zigbee2mqtt-rs

[English](README.md) | [Русский](README.ru.md)

zigbee2mqtt-rs is a Zigbee-to-MQTT bridge for embedded Linux, targeting OpenWrt on aarch64. It implements the bridge and Zigbee stack in Rust and aims to preserve the MQTT, Home Assistant, Windfront and data-format contracts of Node.js Zigbee2MQTT. The bridge uses the original JavaScript device converters through an embedded engine; it does not need Node.js on the router.

## Status and hardware

The R1 core passed hardware acceptance on a Routerich AX3000 v1 (OpenWrt 24.10.8) with a SONOFF Dongle-P (CC2652P, Z-Stack 3.x). The earlier HIL-2 rollback to Node.js was superseded by the **executed production migration (2026-12-02)**: Node.js packages and `/opt/zigbee2mqtt` are removed, and Routerich runs `zigbee2mqtt-rs` only.

Production currently runs the **0.1.2-rc1** validation build (package `0.1.2~rc1-r1`, commit `1be9084`), installed on 2026-12-11 with the same 192 MiB address-space cap, 32 MiB JS heap and memory guard. It is the telemetry-enabled release candidate for a 24 h gate; **0.1.1** (commit `876eac3`, package `0.1.1-r1`) remains the tested rollback baseline, and the final `0.1.2` product build will be telemetry-free. `bridge/state=online`, with a post-start baseline of ~65 MiB VmSize / ~42 MiB RSS. The 2026-12-06 live P0 acceptance completed a converter-triggered `device.interview(true)` on real hardware: other-device reports stayed at 21 ms p50/p95, HTTP and health remained responsive, and RSS stayed around 62 MiB. See [converter coverage](docs/converter-coverage-plan.md).

The implemented adapter family is TI Z-Stack (ZNP over serial or TCP). Z-Stack 1.2 paths, including CC2531, are covered by code and offline tests; hardware acceptance is for the serial Dongle-P. Other adapter families are unsupported. The tested device and API cases do not establish full device-catalog, Windfront or live Home Assistant parity. OTA flashing is outside the verified scope.

See the [R1 acceptance report](docs/hil/2026-11-18-final-r1-acceptance.md), [converter HIL results](docs/hil-readiness.md#12-hil-2-result--2026-11-29), [Z-Stack inventory](docs/zstack-port-inventory.md) and [production migration plan](docs/migration-production.md).

## Architecture and converters

- The Rust Zigbee stack handles ZNP transport, ZDO discovery and interview, ZCL messages, and the device, endpoint and group models. The bridge handles MQTT and Home Assistant discovery and exposes an HTTP/WebSocket API for the separately packaged Windfront UI.
- A bounded [quickjs-oxide](https://github.com/pocket-nexus/quickjs-oxide) worker runs pinned `zigbee-herdsman-converters` JavaScript. The resolver uses model IDs and fingerprints, including manufacturer and endpoint metadata, to select a definition. Device modules load on demand rather than loading the whole catalog.
- The trusted converter source is the project's [pinned GitHub Release](https://github.com/PriZZZrak/zigbee2mqtt-rs/releases/tag/converter-vz2hc-26.139.0-zh-11.3.0-abi1). The packaged manifest pins module sizes and SHA-256 hashes; downloads are verified before activation. Offline mode disables fetching and uses a pre-seeded verified cache or a local package built with the device catalog.
- One trusted external JavaScript converter module (`.js`, `.cjs` or `.mjs`) can be loaded from `external_converters/` under the data directory when `advanced.enable_external_js` is true. External definitions take precedence. Only load code you trust; support is limited to the embedded host APIs.

See the [converter artifact and resolver documentation](docs/converter-artifact-generator.md) and the [bridge integration notes](docs/archive/converter-bridge-integration.md).

## Parity coverage (estimate, 2026-12-06)

These are evidence-based estimates, not a claim of complete parity:

- **Converter host API used by the pinned catalog: effectively 100%** — 41/41
  methods and 25/25 properties implemented, no missing ZCL clusters, commands
  or data types used by the catalog (six numeric manufacturer attributes are
  baselined). Differential replay is `MATCH` on nine cases and golden parity on
  all 36 scenarios, including external Lytko cases.
- **Tracked bridge core surfaces: about 85% PORTED** — 58 of 68 rows in the
  [parity matrix](docs/parity-matrix.md) are `PORTED`; 9 are partial
  (including one trusted external converter module and the offline OTA
  subsystem, whose live acceptance is blocked pending a verified device;
  arbitrary external JS extension modules are not supported), 1 is
  differential-pending and there are no approved behavioural omissions.
- **Whole upstream product: roughly 60–65%** — only the Z-Stack/ZNP adapter
  family is supported; OTA is implemented offline but not hardware-verified or
  enabled in production, and arbitrary external JS extension modules are not
  supported, while one trusted external converter module is. Full
  device-catalog, Home Assistant and Windfront parity is not exhaustively
  verified. Device converters are not rewritten in Rust: the pinned JavaScript
  runs in the embedded engine, so "porting" there means host-API coverage.
- Code volume (indicative only): about 70.8k Rust non-test lines versus about
  96.8k TypeScript lines in the upstream bridge and herdsman core.

The matrix counts are documentation, not a coverage metric; see
[test coverage audit](docs/evidence/test-coverage-audit.md).

## Install on OpenWrt

Packages are built locally with the OpenWrt SDK or published through the [opkg feed](https://prizzzrak.github.io/zigbee2mqtt-rs/feed/Packages) (bridge for `aarch64_cortex-a53` plus a separate Windfront package). Follow the [signed-feed setup](docs/openwrt-packaging.md#router-setup) before `opkg update`/`opkg install`, and verify the version and SHA-256 before installing. The lazy converter loader requires `manifest.json`, `index.z2idx1` and `graph.json` in the packaged artifact. The public feed carries the `0.1.2~rc1-r1` validation package (tag `v0.1.2-rc1`) and `0.1.1-r1` (tag `v0.1.1`, 2026-12-10, the rollback baseline). The final `0.1.2-r1` is published after the 24 h gate passes; the `~rc1` version keeps it sortable below the final package. See the [OpenWrt SDK build instructions](packaging/openwrt-pkg/README.md) and [Releases](https://github.com/PriZZZrak/zigbee2mqtt-rs/releases).

On an existing installation, follow the [production migration plan](docs/migration-production.md) before installing or starting the bridge. It covers backups, free space, exclusive coordinator access and rollback.

## Configuration and startup

On OpenWrt, the data directory is `/etc/zigbee2mqtt`. In `configuration.yaml`, set `mqtt.server`, `mqtt.base_topic` and `serial.port` for your installation; the bridge also uses `database.db` and `state.json`. Set `/etc/zigbee2mqtt-rs/mode` to `on-demand` (default) or `offline` for the SDK package.

On a prepared system with exclusive access to the coordinator, `/etc/init.d/zigbee2mqtt-rs start` starts the service and `/etc/init.d/zigbee2mqtt-rs enable` enables startup at boot. `procd` supervises the process and applies the SDK package's respawn and resource limits. See [OpenWrt packaging and service setup](docs/openwrt-packaging.md).

## Observability and replay

[Remote observability](docs/observability.md) is available only in release-candidate validation builds, where it is opt-in. Those builds record redacted NDJSON diagnostics and can ship them to a separate HTTPS collector through bounded queues and a bounded spool. The shipped product build does not compile the diagnostics or telemetry backend. The [Virtual Node Oracle](tools/virtual-node/README.md) replays recorded or reconstructed cases on a separate server or test machine against the pinned upstream Node.js stack, with the Zigbee host mocked, and compares the results with Rust. It requires neither a coordinator nor production MQTT.

## Development

With stable Rust, run these from the repository root:

```sh
cargo build --locked -p z2m-rs
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets
```

See the [documentation index](docs/README.md), [porting and parity procedure](docs/porting-parity.md) and [oracle tooling](tools/oracle/README.md) for pins, fixtures and differential tests. Node.js is tooling for offline comparisons and artifact builds; it is not a production service in the Rust deployment.

## License

The Rust port is licensed under [GPL-3.0-only](LICENSE). Upstream components retain their own licenses, including MIT for herdsman and the converter catalog and GPL-3.0-or-later for Windfront. See [third-party notices and provenance](THIRD_PARTY_NOTICES.md) and [Corresponding Source for OpenWrt packages](docs/openwrt-packaging.md#corresponding-source).

## Acknowledgements

This repository originated as a fork of Chris Aumann's [chr4/zigbee2mqtt-rs](https://github.com/chr4/zigbee2mqtt-rs) and is now developed independently. Thanks to Koen Kanters and contributors to [Zigbee2MQTT](https://github.com/Koenkk/zigbee2mqtt), the behavioral reference; [zigbee-herdsman](https://github.com/Koenkk/zigbee-herdsman) and [zigbee-herdsman-converters](https://github.com/Koenkk/zigbee-herdsman-converters) for Zigbee protocols and device converters; and the [quickjs-oxide](https://github.com/pocket-nexus/quickjs-oxide) and [Windfront](https://github.com/Nerivec/zigbee2mqtt-windfront) contributors.
