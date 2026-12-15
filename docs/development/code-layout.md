---
description: "How the zigbee2mqtt-rs source code is organised: the workspace crates, their layers and what each one holds."
---

# Code layout

The design, its principles and the planned changes are in
[`docs/architecture.md`](../architecture.md); the coding rules in [`CLAUDE.md`](../../CLAUDE.md).

## Crates

| Module                          | Responsibility                                                                                                                                                                                       |
| ------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `crates/adapter/src/lib.rs`     | `Adapter` trait (send unicast / ZDO broadcast, permit join, backup) and `serial.adapter` dispatch                                                                                                    |
| `crates/adapter/src/ezsp/`      | EmberZNet: serial (SW flow control) → `rsezsp`; herdsman init sequence, network resume/leave/restore/form, actor task                                                                                |
| `crates/adapter/src/znp/`       | Z-Stack: `zigbee-znp` client; herdsman adapter manager (startup strategy, commissioning, NV restore, NIB), AF / ZDO messaging                                                                        |
| `crates/adapter/src/deconz/`    | deCONZ: `zigbee-deconz` frames; herdsman driver (one frame in flight, device state polling, APS queue and confirms), parameter check and rewrite at startup |
| `crates/adapter/src/port.rs`    | The adapter's byte stream: serial port or `tcp://` connection                                                                                                                                        |
| `crates/adapter/src/backup.rs`  | `coordinator_backup.json` (zigpy open coordinator backup format, EmberZNet and Z-Stack metadata)                                                                                                     |
| `crates/protocol/`              | Pure codecs: ZCL (frame, data types, Lumi struct, cluster table subset), ZDO, genOta ids                                                                                                             |
| `crates/zigbee/`                | `Zigbee`: request/response correlation, join/announce/leave, interview, IAS enrollment, configure, polls, converter dispatch, executing actions; emits `CoreEvent`s through its host                 |
| `crates/app/`                   | `App`: names, options, settings, device / group state, groups, `set` / `get`, remove / rename, persistence, events, extensions (`availability/`, `ota/`: index, image, update session, requests); the core's `Host`                                                   |
| `crates/devices/src/`                  | `Definition` model and registry; building blocks: `converters/` (fz / tz), `extends/` (modern extends), `light/` (lights + color), `vendors/` (Tuya, SONOFF, Shelly), exposes; Rhai API in `script/` |
| `crates/devices/definitions/<brand>/<device>.rhai` | Device definitions, one folder per brand, one file per device, bundled into the binary by `crates/devices/build.rs`                                                                                            |
| `crates/api/`                   | zigbee2mqtt topics: `bridge/info`, `bridge/devices`, `bridge/event`, `bridge/response/*`, …, device state, `<name>/set` / `get`; Home Assistant discovery (`homeassistant/discovery/`: exposes → configs, zigbee2mqtt lookup tables in `lookup.json`); the message bus, log forwarding |
| `crates/transport/`             | WebSocket (`/api`, `?token=`) and static web UI, MQTT (rumqttc)                                                                                                                      |
| `crates/model/`, `crates/app/src/config/` | herdsman `database.db` (unknown fields preserved), `configuration.yaml` (write-back on rename / generated keys)                                                                                      |

## Rust stack

- zigbee2mqtt-rs-ezsp (patched rsezsp, in this workspace: `crates/ezsp/`)
- zigbee2mqtt-rs-derive (`#[derive(EnvOverride)]` for the settings, `crates/derive/`)
- zigbee-znp
