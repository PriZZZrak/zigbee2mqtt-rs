---
description: "How much memory zigbee2mqtt-rs uses with no devices, 20 and 100 devices, where it goes, and why it runs on OpenWrt routers and small ARM boards."
---

# Memory and small devices

zigbee2mqtt-rs needs about 2 MB of memory of its own with no devices, 4 MB with 20 devices and
8 MB with 100. Add 13–15 MB of program code, which the kernel shares and can drop when memory runs
short. That is small enough for an OpenWrt router or a Raspberry Pi Zero, next to everything else
the device runs.

## How much memory

| | No devices | 20 devices | 100 devices |
|---|---:|---:|---:|
| Distinct device models | – | 15 | 40 |
| **Memory of its own** (private) | **1.9 MB** | **4.2 MB** | **7.9 MB** |
| Resident memory (`RSS`, code included) | 13.4 MB | 19.1 MB | 23.3 MB |
| Highest resident memory since start | 13.8 MB | 19.9 MB | 25.2 MB |
| Start (to the web UI accepting connections) | 0.2 s | 0.2 s | 0.2 s |
| CPU while idle | 0 % | 0 % | 0.3 % |

Measured on 24 December 2026 with the development version following 0.19.4 (the `linux-amd64` release build). The
configuration was MQTT with [Home Assistant discovery](home-assistant.md), the web UI's WebSocket API, and an
EmberZNet coordinator. The devices were real models (IKEA, Philips Hue, Aqara, SONOFF, Tuya) taken from a
`database.db`, and the web UI had read every retained topic once. With 100 devices the idle CPU is still the
first configuration of the devices. With 20 configured devices nothing runs between messages.

How many distinct models you have matters as well as how many devices: 100 devices of 15 models need 7.1 MB
instead of 7.9 MB.

### Which number to look at

`top`, `htop` and `docker stats` show the resident memory, which includes the program's code. The code is read
from the binary as it runs. It is shared and unmodified, so the kernel drops it when memory runs short and reads
it again when it is needed. The memory a process really takes from the system is the private part, the first
row of the table. On Linux it is the sum of `Private_Dirty` in `/proc/<pid>/smaps`, or `RssAnon` in
`/proc/<pid>/status` (close to it).

The highest resident memory is the peak since start. There is no garbage collector holding on to freed memory
until it runs: what the program frees goes back to the allocator right away. With the static release binaries
(musl), freed memory also goes back to the system.

## What grows with your network

| Each additional | Takes about |
|---|---:|
| device | 36 kB: its database record, state, the `bridge/devices` entry and its Home Assistant discovery messages (retained) |
| device model | 30 kB: its definition, compiled from its script the first time a device of the model needs it |
| open web UI | up to 0.6 MB with 100 devices, while it stays connected: the send buffer of its WebSocket connection, sized by the burst of retained messages a new connection gets |

With 100 devices (40 models), the 7.3 MB of program data (heap) are:

| Part | Size |
|---|---:|
| Definitions of the 40 models | 1.4 MB |
| Home Assistant discovery messages, kept to publish again after the broker reconnects (as zigbee2mqtt) | 1.1 MB |
| Index of the 4,576 bundled definitions and the Rhai engine | 0.7 MB |
| Web UI connection (send buffer) | 0.7 MB |
| MQTT client's send buffer (keeps the size of the discovery burst at start) | 0.6 MB |
| Database records (`database.db`) | 0.6 MB |
| zigbee-herdsman's ZCL tables (attributes, commands) | 0.5 MB |
| Retained `bridge/definitions` and `bridge/devices` | 0.7 MB |
| Everything else (logging, tasks, timers, state) | 0.7 MB |

With no devices, the 1.8 MB of program data are mostly the definition index and the Rhai engine (0.7 MB),
`bridge/definitions` (0.2 MB) and the MQTT client (0.2 MB). The ZCL tables are only built when a device first needs
them.

## Why it runs on OpenWrt and slow ARM boards

* **One static binary.** The [release binaries](getting-started.md#on-an-openwrt-router) for `linux-amd64`,
  `linux-arm64`, `linux-armv7` and `linux-armv6` take 22–25 MB and depend on no library of the system. There is
  no Node.js, no `node_modules`, and nothing to install besides them. The flash a router lacks can be a USB drive.
* **No runtime, no garbage collector.** The program is compiled to machine code. Its memory is what its data
  needs, not a JavaScript heap with room to grow before the next collection.
* **4,576 definitions, compiled only for your devices.** The build reads the index of every bundled definition
  (model IDs, fingerprints) from its script and stores it in the binary as read-only data. At start nothing is
  evaluated. Only the script of a device model you have is compiled, the first time a device of it needs one, so
  you pay for the 15 or 40 models of your network, not for all of them. This is why the start takes 0.2 s whatever
  the network: on a slow ARM board it is that much work, done more slowly.
* **One thread.** Everything runs on a single thread (Tokio's `current_thread` runtime), which suits single-core
  boards like a Raspberry Pi Zero and leaves the other cores of a router to routing. Log files are written on a
  thread of their own, so a slow SD card or flash never holds up the coordinator.
* **Nothing runs while nothing happens.** A message is decoded, converted and published when it arrives. Timers
  run only for what needs them (availability, polling some devices do need, OTA checks, as configured).
* **Read-only data stays in the file.** The definition index, the converters' tables and the program's code are
  never written to. The kernel can share them and drop them under memory pressure, like the code. This is why
  they don't count as memory of its own.
* **Smaller still on 32-bit ARM.** A pointer takes 4 bytes instead of 8, so much of the program's data
  (definitions, records, tables) is smaller on `armv7` and `armv6` than the amd64 figures above.

## Sizing

* **RAM:** 8 MB of its own for 100 devices leaves a router with 128 MB, or a Raspberry Pi Zero with 512 MB, almost
  all of its memory for its own work. In a container, a memory limit of 64 MB leaves ample room for a network of
  100 devices. The program's code counts against a container's limit too, but the kernel reclaims it first.
* **Flash:** 22–25 MB for the binary, plus the web UI (about 7 MB) if you want it. The data directory stays
  small: `database.db` took about 100 kB for 100 devices, plus `state-v2.json` and the log.
* **CPU:** any ARMv6 or newer core with a floating-point unit, or x86-64. With 100 devices the measurement above
  used 0.3 % of one desktop core, so even a slow core is idle most of the time.
