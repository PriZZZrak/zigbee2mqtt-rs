# zigbee2mqtt-rs

[English](README.md) | [Русский](README.ru.md)

zigbee2mqtt-rs is a Zigbee-to-MQTT bridge for embedded Linux, targeting OpenWrt on aarch64. It implements the bridge and Zigbee stack in Rust and aims to preserve the MQTT, Home Assistant, Windfront and data-format contracts of Node.js Zigbee2MQTT. The bridge uses the original JavaScript device converters through an embedded engine; it does not need Node.js on the router.

## Status and hardware

The R1 core passed hardware acceptance on a Routerich AX3000 v1 (OpenWrt 24.10.8) with a SONOFF Dongle-P (CC2652P, Z-Stack 3.x). A subsequent attended converter test resumed the existing network, resolved three devices and verified the SZ-T04 sensor path from raw Zigbee reports to fresh MQTT publications. The test ended with a rollback to Node.js. **Production migration is prepared, not executed.**

The implemented adapter family is TI Z-Stack (ZNP over serial or TCP). Z-Stack 1.2 paths, including CC2531, are covered by code and offline tests; hardware acceptance is for the serial Dongle-P. Other adapter families are unsupported. The tested device and API cases do not establish full device-catalog, Windfront or live Home Assistant parity. OTA flashing is outside the verified scope.

See the [R1 acceptance report](docs/hil/2026-11-18-final-r1-acceptance.md), [converter HIL results](docs/hil-readiness.md#12-hil-2-result--2026-11-29), [Z-Stack inventory](docs/zstack-port-inventory.md) and [production migration plan](docs/migration-production.md).

## Architecture and converters

- The Rust Zigbee stack handles ZNP transport, ZDO discovery and interview, ZCL messages, and the device, endpoint and group models. The bridge handles MQTT and Home Assistant discovery and exposes an HTTP/WebSocket API for the separately packaged Windfront UI.
- A bounded [quickjs-oxide](https://github.com/pocket-nexus/quickjs-oxide) worker runs pinned `zigbee-herdsman-converters` JavaScript. The resolver uses model IDs and fingerprints, including manufacturer and endpoint metadata, to select a definition. Device modules load on demand rather than loading the whole catalog.
- The trusted converter source is the project's [pinned GitHub Release](https://github.com/PriZZZrak/zigbee2mqtt-rs/releases/tag/converter-vz2hc-26.125.0-zh-11.2.0-abi1). The packaged manifest pins module sizes and SHA-256 hashes; downloads are verified before activation. Offline mode disables fetching and uses a pre-seeded verified cache or a local package built with the device catalog.
- One trusted external JavaScript converter module (`.js`, `.cjs` or `.mjs`) can be loaded from `external_converters/` under the data directory when `advanced.enable_external_js` is true. External definitions take precedence. Only load code you trust; support is limited to the embedded host APIs.

See the [converter artifact and resolver documentation](docs/converter-artifact-generator.md) and the [bridge integration notes](docs/converter-bridge-integration.md).

## Install on OpenWrt

Development packages are available through the [opkg feed](https://prizzzrak.github.io/zigbee2mqtt-rs/feed/Packages): the bridge for `aarch64_cortex-a53` and a separate Windfront package. Follow the [signed-feed setup](docs/openwrt-packaging.md#router-setup) before running `opkg update` and `opkg install zigbee2mqtt-rs`. The published `0.0.1-hil1-r1` IPK lacks `graph.json` and cannot start the lazy converter loader; use a verified local `.ipk` for converter testing (see the [OpenWrt SDK build instructions](packaging/openwrt-pkg/README.md)). See [Releases](https://github.com/PriZZZrak/zigbee2mqtt-rs/releases) for published artifacts.

On an existing installation, follow the [production migration plan](docs/migration-production.md) before installing or starting the bridge. It covers backups, free space, exclusive coordinator access and rollback.

## Configuration and startup

On OpenWrt, the data directory is `/etc/zigbee2mqtt`. In `configuration.yaml`, set `mqtt.server`, `mqtt.base_topic` and `serial.port` for your installation; the bridge also uses `database.db` and `state.json`. Set `/etc/zigbee2mqtt-rs/mode` to `on-demand` (default) or `offline` for the SDK package.

On a prepared system with exclusive access to the coordinator, `/etc/init.d/zigbee2mqtt-rs start` starts the service and `/etc/init.d/zigbee2mqtt-rs enable` enables startup at boot. `procd` supervises the process and applies the SDK package's respawn and resource limits. See [OpenWrt packaging and service setup](docs/openwrt-packaging.md).

## Observability and replay

[Remote observability](docs/observability.md) is opt-in. The bridge records redacted NDJSON diagnostics and can ship them to a separate HTTPS collector through bounded queues and a bounded spool. The [Virtual Node Oracle](tools/virtual-node/README.md) replays recorded or reconstructed cases on a separate server or test machine against the pinned upstream Node.js stack, with the Zigbee host mocked, and compares the results with Rust. It requires neither a coordinator nor production MQTT.

## Development

With stable Rust, run these from the repository root:

```sh
cargo build --locked -p z2m-rs
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets
```

See the [documentation index](docs/README.md), [porting and parity procedure](docs/porting-parity.md) and [oracle tooling](tools/oracle/README.md) for pins, fixtures and differential tests. Node.js is tooling for offline comparisons and artifact builds; it is not a production service in the Rust deployment.

## License

The repository contains material under multiple licenses, including GPL-3.0 material from Zigbee2MQTT. MIT is the proposed license for independently authored project code; the license scope for the Rust bridge and workspace is unresolved. See the [provenance audit and third-party notices](THIRD_PARTY_NOTICES.md) for source locations, component licenses and distribution limitations.

## Acknowledgements

This repository originated as a fork of Chris Aumann's [chr4/zigbee2mqtt-rs](https://github.com/chr4/zigbee2mqtt-rs) and is now developed independently. Thanks to Koen Kanters and contributors to [Zigbee2MQTT](https://github.com/Koenkk/zigbee2mqtt), the behavioral reference; [zigbee-herdsman](https://github.com/Koenkk/zigbee-herdsman) and [zigbee-herdsman-converters](https://github.com/Koenkk/zigbee-herdsman-converters) for Zigbee protocols and device converters; and the [quickjs-oxide](https://github.com/pocket-nexus/quickjs-oxide) and [Windfront](https://github.com/Nerivec/zigbee2mqtt-windfront) contributors.
