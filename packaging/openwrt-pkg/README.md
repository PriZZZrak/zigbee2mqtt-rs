# OpenWrt SDK package

`HERDSMAN_DIR=<npm node_modules/zigbee-herdsman> build.sh <sdk> <binary>
<artifact> <out> [--with-devices] [version]` is the primary packaging path.
`HERDSMAN_DIR` is required; the script verifies its `package.json` version and
`dist/index.js`. It copies this package definition into the SDK, stages:

- the stripped aarch64-musl binary,
- `manifest.json`, `index.z2idx1`, `graph.json`, `dist/index.js`, `dist/models-index.json`,
  `dist/converters/`, `dist/lib/` (no device catalog by default),
- the pinned `zigbee-herdsman` JS,
- the init script, `mode` file and disabled-by-default `diagnostics.env`,
- upstream license texts and third-party notices under
  `/usr/share/zigbee2mqtt-rs/licenses/`,

then runs `make package/zigbee2mqtt-rs/compile` and copies the resulting ipk.
See the [packaging guide](../../docs/openwrt-packaging.md) for installation and
[third-party notices](../../THIRD_PARTY_NOTICES.md) for licensing.
For public distribution, run `sh packaging/openwrt-pkg/source.sh <archive>
<version>` from the exact source checkout. Set `Z2M_SOURCE_NOTICE` to a
`SOURCE.txt` containing its published URL and SHA-256 when building the IPK,
and publish the archive alongside the IPK. See the
[Corresponding Source instructions](../../docs/openwrt-packaging.md#corresponding-source).

Modes (`/etc/zigbee2mqtt-rs/mode`):

- `on-demand` (default): `Z2M_CONVERTER_FETCH=https`,
  `Z2M_CONVERTER_ALLOW_NETWORK=1`; the manifest `modules.retrieval` points at
  the trusted GitHub Release.
- `offline`: `FETCH=file`, `ALLOW_NETWORK=0`; requires a pre-seeded verified
  cache or a `--with-devices` package variant.

Missing definitions are reported per device and module; there is no silent
fallback. `ulimit -v 196608` (192 MB address space, 2026-12-10) is based on the
live bridge baseline (~86 MB VmSize / 60 MB RSS) and the 2026-12-05…10 telemetry
sessions that climbed to 130 MB at the old 128 MB cap. The 32 MB JS heap limit
and memory guard are documented in `docs/hil-readiness.md`.
