# zigbee2mqtt-rs

[English](README.md) | [Русский](README.ru.md)

A Zigbee-to-MQTT bridge written in Rust for OpenWrt on aarch64. It targets Routerich AX3000 v1 (OpenWrt 24.10.8) with a 192 MiB address-space budget and a SONOFF Dongle-P (CC2652P, Z-Stack 3.x), preserves the MQTT, Home Assistant and Windfront contracts of Node.js Zigbee2MQTT, and runs the pinned upstream JavaScript device converters in an embedded engine. **Node.js is not needed on the router.**

In production on the reference router since 2026-12-02: Node.js Zigbee2MQTT is removed, and the router runs this bridge only.

Scope: TI Z-Stack adapters (ZNP over serial or TCP), including the Z-Stack 1.2 / CC2531 paths covered by code and offline tests. Not in scope: other adapter families, OTA flashing on hardware (implemented offline only), exhaustive device-catalog / Home Assistant / Windfront parity, and arbitrary external JS extensions. See [status and limitations](docs/STATUS.md#limitations).

## Quick start

Binary packages are published in the [signed opkg feed](https://prizzzrak.github.io/zigbee2mqtt-rs/feed/Packages) for `aarch64_cortex-a53`; the Windfront UI is a separate package. On the router, verify that `usign -F -p` prints the feed key fingerprint `70a94d533b5a96a5` before importing the key:

```sh
wget -O /tmp/z2m-feed.pub https://prizzzrak.github.io/zigbee2mqtt-rs/feed/public.key
usign -F -p /tmp/z2m-feed.pub
opkg-key add /tmp/z2m-feed.pub
printf '\nsrc/gz z2m_rs https://prizzzrak.github.io/zigbee2mqtt-rs/feed\n' >> /etc/opkg/customfeeds.conf
opkg update
opkg install zigbee2mqtt-rs
# optional UI
opkg install zigbee2mqtt-windfront
```

Keep signature verification enabled and check free overlay space first. If Node.js Zigbee2MQTT is already installed, back up the data directory and stop the old service; the migration procedure in the [installation guide](docs/openwrt-packaging.md) covers backups, free space, exclusive coordinator access and rollback.

Create `/etc/zigbee2mqtt/configuration.yaml` with at least:

```yaml
mqtt:
  server: mqtt://192.168.1.10:1883
  base_topic: zigbee2mqtt
serial:
  port: /dev/ttyUSB0
```

With exclusive access to the coordinator, start the service:

```sh
/etc/init.d/zigbee2mqtt-rs start
/etc/init.d/zigbee2mqtt-rs enable
```

Converter modules are downloaded on demand from the pinned Release and verified before activation. `/etc/zigbee2mqtt-rs/mode` selects `on-demand` (default) or `offline`. Data directory, service limits, converter modes, external converters and the full settings schema: [configuration and service](docs/openwrt-packaging.md#data-and-procd).

## Development

```sh
cargo build --locked -p z2m-rs
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets
```

Node.js and tsx are used only for offline oracle/replay comparisons and artifact builds; they are not part of the production deployment.

## License

The Rust port is licensed under [GPL-3.0-only](LICENSE). Upstream components retain their own licenses, including MIT for herdsman and the converter catalog and GPL-3.0-or-later for Windfront. See [third-party notices and provenance](THIRD_PARTY_NOTICES.md).

## Acknowledgements

This repository originated as a fork of Chris Aumann's [chr4/zigbee2mqtt-rs](https://github.com/chr4/zigbee2mqtt-rs) and is now developed independently. Thanks to Koen Kanters and contributors to [Zigbee2MQTT](https://github.com/Koenkk/zigbee2mqtt), the behavioral reference; [zigbee-herdsman](https://github.com/Koenkk/zigbee-herdsman) and [zigbee-herdsman-converters](https://github.com/Koenkk/zigbee-herdsman-converters) for Zigbee protocols and device converters; and the [quickjs-oxide](https://github.com/pocket-nexus/quickjs-oxide) and [Windfront](https://github.com/Nerivec/zigbee2mqtt-windfront) contributors.
