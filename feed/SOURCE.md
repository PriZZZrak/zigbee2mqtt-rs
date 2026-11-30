# OpenWrt package source

Every newly published IPK has a matching `*.source.tar.gz` in the
[same feed directory](https://prizzzrak.github.io/zigbee2mqtt-rs/feed/):
replace `.ipk` in the `Filename` field in `Packages` with `.source.tar.gz`.
The package's `SOURCE.txt` records the download URL and SHA-256. The bridge
source bundle carries the exact checkout, locked Rust dependencies, packaging
scripts and pinned upstream converter sources; the separate Windfront bundle
carries its exact upstream tree, lockfile and packaging recipe.

The pre-bundle packages remain byte-for-byte unchanged. These are the
identified source revisions for the older feed packages:

| Published IPK version | Bridge or frontend source | Packaging recipe |
|---|---|---|
| `0.0.1-dev.1` | [v0.0.1-dev.1](https://github.com/PriZZZrak/zigbee2mqtt-rs/tree/v0.0.1-dev.1) | [Build workflow](https://github.com/PriZZZrak/zigbee2mqtt-rs/blob/v0.0.1-dev.1/.github/workflows/z2m-rs-package.yml) |
| `0.0.1-dev.3` | [v0.0.1-dev.3](https://github.com/PriZZZrak/zigbee2mqtt-rs/tree/v0.0.1-dev.3) | [Build workflow](https://github.com/PriZZZrak/zigbee2mqtt-rs/blob/v0.0.1-dev.3/.github/workflows/z2m-rs-package.yml) |
| `0.0.1-dev.4` | [v0.0.1-dev.4](https://github.com/PriZZZrak/zigbee2mqtt-rs/tree/v0.0.1-dev.4) | [Build workflow](https://github.com/PriZZZrak/zigbee2mqtt-rs/blob/v0.0.1-dev.4/.github/workflows/z2m-rs-package.yml) |
| `0.0.1-hil1-r1` | [v0.0.1-hil1](https://github.com/PriZZZrak/zigbee2mqtt-rs/tree/v0.0.1-hil1) | [Build workflow](https://github.com/PriZZZrak/zigbee2mqtt-rs/blob/v0.0.1-hil1/.github/workflows/z2m-rs-package.yml), [pinned converter Release](https://github.com/PriZZZrak/zigbee2mqtt-rs/releases/tag/converter-vz2hc-26.125.0-zh-11.2.0-abi1) |
| Windfront `2.15.1` | [Upstream source at fbe6e2d](https://github.com/Nerivec/zigbee2mqtt-windfront/tree/fbe6e2d7d508e23869efef86c71b2f3669c0022d) | [Build workflow](https://github.com/PriZZZrak/zigbee2mqtt-rs/blob/windfront-v2.15.1/.github/workflows/windfront-package.yml) |
