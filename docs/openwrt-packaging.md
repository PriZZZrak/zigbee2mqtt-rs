# OpenWrt packages and service setup

Development packages are published to the
[signed opkg feed](https://prizzzrak.github.io/zigbee2mqtt-rs/feed/Packages).
The target is Routerich AX3000 v1 / OpenWrt 24.10 (`aarch64_cortex-a53`).
The `zigbee2mqtt-rs` package provides the bridge; `zigbee2mqtt-windfront`
(`all`) provides optional UI assets. Older feed versions of the bridge declare
an exact Windfront dependency; install the matching Windfront package if
using the UI with a newer SDK build. The bridge checks the installed UI
version against [`packaging/windfront.version`](../packaging/windfront.version).

R1 and subsequent converter tests were attended hardware sessions. The
[HIL-2 report](hil-readiness.md#12-hil-2-result--2026-11-29) records the rollback
to Node.js. The [production migration](migration-production.md) was executed on
2026-12-02. Production currently runs the `0.1.2~rc1-r1` RC package after the
telemetry-free `0.1.2-r1` test failed at 6 h (native growth, guard worker
restart); telemetry is ruled out as the cause. The public feed still carries
`0.1.2~rc1-r1` and `0.1.1-r1`; `0.1.2-r1` is not published. `0.1.2~rc1-r1` and
`0.1.1-r1` remain rollback baselines. Do not install on an existing deployment
without following the migration procedure, including verified backups and
exclusive coordinator access.
The published `0.0.1-hil1-r1` IPK lacks `graph.json` and cannot start the lazy
converter loader. For converter testing, use a verified local SDK build
instead of that feed package.

## Router setup

On a prepared system, verify the feed public key against a trusted copy
before importing it. The fingerprint recorded for the signed feed is
`70a94d533b5a96a5`; confirm with the maintainer if it changes.

```sh
wget -O /tmp/z2m-feed.pub https://prizzzrak.github.io/zigbee2mqtt-rs/feed/public.key
usign -F -p /tmp/z2m-feed.pub
```

After verifying the fingerprint, add the key and feed once:

```sh
opkg-key add /tmp/z2m-feed.pub
printf '\nsrc/gz z2m_rs https://prizzzrak.github.io/zigbee2mqtt-rs/feed\n' >> /etc/opkg/customfeeds.conf
opkg update
opkg install zigbee2mqtt-rs
# Optional for SDK builds without a Windfront package dependency:
opkg install zigbee2mqtt-windfront
```

Keep signature verification enabled. Confirm free overlay space against the
chosen package's `Installed-Size` and allow space for cache and runtime data.
The converter-enabled IPK in the 2026-11-27
[verified build](https://github.com/PriZZZrak/zigbee2mqtt-rs/actions/runs/46016877970)
reported `Installed-Size: 23,818,240` bytes, excluding Windfront and the cache.

## Data and procd

The SDK service sets `ZIGBEE2MQTT_DATA=/etc/zigbee2mqtt`, where it reads
`configuration.yaml` and uses `database.db` and `state.json`. Set the MQTT broker
and base topic, and the Z-Stack serial path for the installation. The optional
Windfront package installs to `/usr/share/zigbee2mqtt/windfront`, an asset path
the bridge checks by default.

With exclusive ownership of the coordinator available:

```sh
/etc/init.d/zigbee2mqtt-rs start
/etc/init.d/zigbee2mqtt-rs enable
logread -e zigbee2mqtt-rs
```

The [SDK init script](../packaging/openwrt-pkg/zigbee2mqtt-rs/files/zigbee2mqtt-rs.init)
uses `procd` with `respawn 3600 5 5` and a 192 MiB virtual address-space cap (2026-12-10; the live bridge baseline plus growth exceeded the earlier 128 MiB cap).
It creates cache and runtime directories under `/var/lib/zigbee2mqtt-rs`;
ensure the backing filesystem is persistent if offline operation must survive
reboot. Follow the migration guide for backup and sysupgrade data retention;
the older feed packages' post-install behavior is not a guarantee for SDK builds.

Set `/etc/zigbee2mqtt-rs/mode` to:

- `on-demand` (default): download device modules from the pinned Release and
  verify size and hash before activation.
- `offline`: disable downloading; use a pre-seeded verified cache or an IPK
  built with `--with-devices`.

`advanced.enable_external_js: true` enables trusted CommonJS converter modules
(`.js`/`.cjs`) under `/etc/zigbee2mqtt/external_converters/`; all files load in
filename order, `.mjs`/ESM is rejected. `Z2M_CONVERTER_EXTERNAL` is no longer
required. For optional
`/etc/zigbee2mqtt-rs/diagnostics.env` settings, see
[observability](observability.md).

## Build and publication

- The [SDK build](../packaging/openwrt-pkg/README.md) consumes the stripped
  musl binary, a verified converter artifact (including `graph.json`), and
  pinned herdsman JS. The default IPK carries shared JS and the index but
  omits the device catalog. Vendor-specific modules remain in Releases.
- The [`z2m-rs-package` workflow](../.github/workflows/z2m-rs-package.yml)
  verifies the pinned Release and the regenerated manifest/index before
  building and inspecting the IPK. The [`windfront-package` workflow](../.github/workflows/windfront-package.yml)
  packages the pinned npm build separately with its GPL license and upstream
  source reference. Both workflows publish to `gh-pages/feed`.
- The [`converter-artifacts` workflow](../.github/workflows/converter-artifacts.yml)
  runs the determinism, manifest, resolver, ZCL/ZDO and golden gates.
  The [Release descriptor](../packaging/converter-release.json) pins the
  versioned tag, module source versions and ABI; the workflow rejects
  attempts to overwrite that Release.
- Product packages are built without the `telemetry` Cargo feature, so no
  diagnostics/telemetry code is compiled into the shipped binary. Release
  candidates (`*-rc*` tags) are built with `--features telemetry` for the
  validation window and are published as GitHub prereleases; the final release
  is telemetry-free.
- The feed uses `USIGN_PRIVATE_KEY` and `USIGN_PUBLIC_KEY` repository secrets.
  Set both to the full respective `usign` key files. Never commit the private
  key. The feed update workflows share the `opkg-feed` concurrency group.

## Corresponding Source

Every newly published IPK has a matching `*.source.tar.gz` in the
[same directory as the feed index](https://prizzzrak.github.io/zigbee2mqtt-rs/feed/Packages):
replace `.ipk` in the `Filename` field in `Packages` with `.source.tar.gz`.
The package's `SOURCE.txt` records the download URL and SHA-256. The bridge
source bundle carries the exact checkout, locked Rust dependencies, packaging
scripts and pinned upstream converter sources; the separate Windfront bundle
carries its exact upstream tree, lockfile and packaging recipe.

The pre-bundle packages remain byte-for-byte unchanged. These are the
identified source revisions for the older feed packages (the current Windfront
pin is `2.15.5`; `2.15.1` is historical):

| Published IPK version | Bridge or frontend source | Packaging recipe |
|---|---|---|
| `0.0.1-dev.1` | [v0.0.1-dev.1](https://github.com/PriZZZrak/zigbee2mqtt-rs/tree/v0.0.1-dev.1) | [Build workflow](https://github.com/PriZZZrak/zigbee2mqtt-rs/blob/v0.0.1-dev.1/.github/workflows/z2m-rs-package.yml) |
| `0.0.1-dev.3` | [v0.0.1-dev.3](https://github.com/PriZZZrak/zigbee2mqtt-rs/tree/v0.0.1-dev.3) | [Build workflow](https://github.com/PriZZZrak/zigbee2mqtt-rs/blob/v0.0.1-dev.3/.github/workflows/z2m-rs-package.yml) |
| `0.0.1-dev.4` | [v0.0.1-dev.4](https://github.com/PriZZZrak/zigbee2mqtt-rs/tree/v0.0.1-dev.4) | [Build workflow](https://github.com/PriZZZrak/zigbee2mqtt-rs/blob/v0.0.1-dev.4/.github/workflows/z2m-rs-package.yml) |
| `0.0.1-hil1-r1` | [v0.0.1-hil1](https://github.com/PriZZZrak/zigbee2mqtt-rs/tree/v0.0.1-hil1) | [Build workflow](https://github.com/PriZZZrak/zigbee2mqtt-rs/blob/v0.0.1-hil1/.github/workflows/z2m-rs-package.yml), [pinned converter Release](https://github.com/PriZZZrak/zigbee2mqtt-rs/releases/tag/converter-vz2hc-26.125.0-zh-11.2.0-abi1) |
| Windfront `2.15.1` | [Upstream source at fbe6e2d](https://github.com/Nerivec/zigbee2mqtt-windfront/tree/fbe6e2d7d508e23869efef86c71b2f3669c0022d) | [Build workflow](https://github.com/PriZZZrak/zigbee2mqtt-rs/blob/windfront-v2.15.1/.github/workflows/windfront-package.yml) |
| Windfront `2.15.5` | [Upstream source at v2.15.5](https://github.com/Nerivec/zigbee2mqtt-windfront/tree/v2.15.5) | [Build workflow](https://github.com/PriZZZrak/zigbee2mqtt-rs/blob/windfront-v2.15.5/.github/workflows/windfront-package.yml) |

See [third-party notices](../THIRD_PARTY_NOTICES.md) for provenance and the
remaining issues with historical distributions.
