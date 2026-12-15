---
description: "Install zigbee2mqtt-rs as a drop-in replacement for zigbee2mqtt: swap the Docker image or run cargo install, and keep your configuration.yaml and database.db."
---

# Getting started

## Install

Just replace docker image `koenkk/zigbee2mqtt` with `docker.io/founek2/zigbee2mqtt-rs:latest`. Or you install it directly via `cargo install zigbee2mqtt-rs`. 

> It should work out of box, but be sure to always backup your data just in case

Coming from zigbee2mqtt? Stop it first (only one process can open the serial port), then point
zigbee2mqtt-rs at the same data directory: `configuration.yaml`, `database.db`, `state.json` and
`coordinator_backup.json` are used as they are. **Make a backup first.**

## Run from source

```sh
./scripts/fetch-assets.sh                 # web UI (windfront) + settings schema into ./assets
mkdir -p data && cp examples/configuration.yaml data/
# edit data/configuration.yaml: serial.port, mqtt.server, network keys of your existing z2m
cargo run --release -- --data data
```

* The device definitions (`crates/devices/definitions/<brand>/<device>.rhai`) are compiled into the binary (build script `crates/devices/build.rs`), so the binary is all that is
  needed (plus the optional web UI in `assets/`, the frontend API works without it). `--devices DIR` uses the scripts
  of a directory instead, e.g. `--devices devices` while editing them without rebuilding.
* `--data DIR` is the data directory (configuration.yaml, database.db, ...), `data` by default. `ZIGBEE2MQTT_DATA`
  (like zigbee2mqtt) overrides both, also the Docker image's `--data /app/data`.
* `--no-adapter` runs without a dongle (API + web UI only).
* `--assets DIR` holds the web UI (`DIR/frontend`, served when `frontend.package_dir` isn't set) and the settings schema
  that `scripts/fetch-assets.sh` downloads; by default `assets` next to the executable, else `assets` in the working
  directory.
* `--external-devices DIR` (default `<data>/external_converters`, like zigbee2mqtt's; the directory may be
  missing): your own `*.rhai` definitions (directly or in subfolders, e.g. one per brand), same API as
  `crates/devices/definitions/`. They take precedence over the built-in definitions for the same device (like
  zigbee2mqtt's external converters) and are published with `"source": "external"` in `bridge/devices`, so the
  frontend shows them as external. A script that doesn't load is renamed to `<name>.rhai.invalid` and logged.
  The frontend's converter editor (Dev console) and `bridge/request/converter/save` / `remove` change them
  without a restart.
  How to write one: [Support new devices](../device-support/support-new-devices.md).
* Logging: `advanced.log_level` or `RUST_LOG=zigbee2mqtt_rs=debug`. `bridge/logging` (MQTT and the web UI) carries
  the lines at `advanced.log_level` and above, debug lines only with `advanced.log_debug_to_mqtt_frontend: true`
  (read at start, like zigbee2mqtt). Logs go to the console only unless `advanced.log_output` adds `file` or
  `syslog` (see [Configuration](configuration.md)).
* Stop zigbee2mqtt first, only one process can open the serial port.
* An existing zigbee2mqtt `data/` directory (configuration.yaml, database.db, state.json, coordinator_backup.json)
  can be used directly. **Make a backup first.**
* Device state is kept in `state-v2.json` with the time each property was last updated:
  `{"<ieee>": {"<property>": {"value": ..., "timestamp": <epoch ms>}}}`. zigbee2mqtt's `state.json` is only read
  when there is no `state-v2.json` yet (its properties get the file's modification time) and is never written, so
  zigbee2mqtt run on the same data directory later starts from its own, older state. Like zigbee2mqtt, the state is
  written every 5 minutes (when it changed) and at shutdown, never with `advanced.cache_state_persistent: false`.
  `advanced.cache_state_save_interval` (seconds, zigbee2mqtt-rs only; env
  `ZIGBEE2MQTT_CONFIG_ADVANCED_CACHE_STATE_SAVE_INTERVAL`) changes the interval (0: only at shutdown); it is read at start.
