# Matter bridge plan

Status: plan (December 2026, nothing built yet; rs-matter 0.5.1, Matter 1.6). This document
describes a native Matter bridge in zigbee2mqtt-rs. It exposes the Zigbee devices and groups to
Matter controllers: Apple Home, Google Home, Amazon Alexa, SmartThings and Home Assistant's
Matter integration. It covers how the bridge works, where the code goes, what is mapped to what,
and the order of the work, with estimates and the risks that could change them.

The alternative is to run [matterbridge-zigbee2mqtt](https://github.com/Luligu/matterbridge-zigbee2mqtt)
(Node, matter.js) against our MQTT topics. That works today, needs no code here, and is what
users should run until this plan is done (see [section 12](#12-alternatives)).

Contents:

1. [Goals](#1-goals)
2. [How it works](#2-how-it-works)
3. [The Matter stack](#3-the-matter-stack)
4. [Where the code goes](#4-where-the-code-goes)
5. [Threads and channels](#5-threads-and-channels)
6. [Endpoints](#6-endpoints)
7. [Mapping exposes to Matter](#7-mapping-exposes-to-matter)
8. [Data flow](#8-data-flow)
9. [Commissioning, settings and storage](#9-commissioning-settings-and-storage)
10. [Testing](#10-testing)
11. [Phases](#11-phases)
12. [Alternatives](#12-alternatives)
13. [Risks](#13-risks)
14. [Open questions](#14-open-questions)

## 1. Goals

* **Every supported device appears in Matter.** Every device that has a definition, has finished
  its interview and isn't disabled becomes a bridged device, as long as at least one of its
  exposes has a Matter equivalent. Groups of lights, switches and covers are optional.
* **Matter is another API, not a new core.** The bridge reads names, state and exposes from `App`
  and sends commands through `App::set_on` / `set_group`, the same path that MQTT `set` takes.
  `crates/zigbee` and `crates/app` don't change, apart from a settings section and the wiring
  (architecture.md section 5: "a crate next to `z2m-api`; `app` and below unchanged").
* **One process, small footprint.** No Node.js and no second container. It runs on a Pi Zero
  next to everything else. The stack is behind a Cargo feature, so builds without Matter don't
  grow.
* **Works without MQTT.** Matter works with `mqtt.enabled: false`. Unlike the Home Assistant
  extension, it doesn't publish anything to topics.

Non-goals:

* Matter certification (see [section 13](#13-risks)).
* Being a Matter controller. Commissioning Matter devices into this process, as matterjs-server
  and python-matter-server do, is a different product.
* Thread border router functions.
* zigbee2mqtt parity. zigbee2mqtt has no Matter bridge, so nothing has to match byte for byte.
  matterbridge-zigbee2mqtt's mapping is the reference where ecosystems need a particular shape.

## 2. How it works

A Matter bridge is one Matter node on the LAN, reachable over IPv6 UDP (port 5540) and announced
by mDNS. After a controller commissions it (QR code or the 11 digit manual code), the controller
sees this tree of endpoints:

```
endpoint 0   Root Node        (Basic Information, Access Control, network commissioning, ...)
endpoint 1   Aggregator       Descriptor.PartsList = [2, 3, 4, ...]
endpoint 2   Bridged Node + Extended Color Light     "Kitchen lamp"   ← 0x00178801...
endpoint 3   Bridged Node + Temperature Sensor + Humidity Sensor  "Bathroom"
                 + Power Source (battery)
endpoint 4   Bridged Node                            "Wall switch 2 gang"
endpoint 5     └ On/Off Plug-in Unit                 (Zigbee endpoint "l1")
endpoint 6     └ On/Off Plug-in Unit                 (Zigbee endpoint "l2")
...
```

Each bridged device carries **Bridged Device Basic Information**:

* `NodeLabel` is the friendly name.
* `Reachable` is the availability.
* `UniqueID` and `SerialNumber` are the IEEE address.
* `VendorName` and `ProductName` are the definition's vendor and model.

Its other clusters are built from the device's exposes, as Home Assistant discovery does today
(`crates/api/src/homeassistant/discovery/`).

At run time:

* **Zigbee → Matter:**
  * A state change (`AppEvent::StateChanged`) updates the endpoint's attribute values, and rs-matter
    reports them to the subscribed controllers.
  * Availability updates `Reachable`.
  * A joined, removed or renamed device adds, removes or relabels an endpoint.
* **Matter → Zigbee:**
  * A command (`OnOff.On`, `LevelControl.MoveToLevel`, `DoorLock.LockDoor`, ...) or an attribute
    write (a thermostat setpoint) becomes a zigbee2mqtt `set` payload (`{"state": "ON"}`,
    `{"brightness": 128, "transition": 1}`) for `App::set_on`.
  * Attribute reads are answered from the cached state. They never reach the Zigbee device, so a
    sleeping sensor never makes a controller time out.

## 3. The Matter stack

[rs-matter](https://github.com/project-chip/rs-matter) is the only Rust Matter stack. It belongs to
the CSA's project-chip organisation and is licensed Apache-2.0. Version 0.5.1 implements Matter
1.6 and runs on `std` Linux. What it gives us:

* Commissioning over Ethernet or Wi-Fi networks that are already up (PASE), operational sessions
  (CASE), fabrics, ACLs and the Interaction Model (read, write, invoke, subscribe).
* mDNS. The `builtin` responder needs no Avahi, which matters in Docker and on small systems.
* Generated cluster types for the whole data model. Handlers already exist for OnOff,
  LevelControl, ColorControl, Thermostat, Groups, Descriptor and ModeSelect.
* A bridge example (`examples/src/bin/bridge.rs`) with an Aggregator and two Bridged Nodes.

What it does not give us (to be confirmed in phase 1):

* **Dynamic endpoints.** The example builds its node as a `const`. A bridge whose devices come and
  go needs a node built at run time, from a `Vec`, through rs-matter's `MetaData` trait.
* **A complete Bridged Device Basic Information handler.** In the example, `UniqueID` and
  `KeepActive` are `todo!()`, there is no `NodeLabel`, and `Reachable` is always true.
* **Handlers for the other clusters we need:** WindowCovering, DoorLock, the measurement clusters,
  BooleanState, OccupancySensing, PowerSource, Switch events, FanControl, SmokeCoAlarm and the
  electrical measurement clusters. The cluster types are generated; we write the handlers.
* **A stable API.** Its README says so. Each upgrade may need fixes.

The stack is pinned to one version and kept behind `crates/matter/src/stack/`, the only module
that names rs-matter types (section 4). An upgrade then touches one module.

## 4. Where the code goes

A new workspace crate, `crates/matter` (`matter::`). It is a sibling of `crates/api`: both sit on
`crates/app`, and neither depends on the other. The root package wires it in `src/runtime.rs`
next to the Home Assistant extension, behind the `matter` Cargo feature.

| Module | Holds | rs-matter types |
|---|---|---|
| `lib.rs` | `Matter`, the `Extension` (`NAME = "matter"`); starts the stack thread, runs the event loop | no |
| `model/` | the bridge model: `Bridged` (one device or group), `Part` (one Matter endpoint: device types, clusters, attribute values), `Command` (Matter → `set` payload), `Update` (state → attribute changes) | no |
| `map/` | exposes → `Part`s, state → attribute values, commands → `set` payloads; one file per family: `light.rs`, `switch.rs`, `cover.rs`, `lock.rs`, `climate.rs`, `sensor.rs`, `action.rs`, `power.rs`, `fan.rs` | no |
| `ids.rs` | endpoint ID allocation, persisted (section 6) | no |
| `stack/` | rs-matter: the node and its runtime `MetaData`, cluster handlers that read the attribute mirror and send `Command`s, storage, mDNS, commissioning codes | **yes** |

`model/` and `map/` are pure and synchronous. They take JSON exposes and payloads and return
values, so they get unit tests without a network, and an rs-matter upgrade doesn't touch them.

The CLAUDE.md layer table and the architecture.md module map get a line for `crates/matter`
(holds: the Matter bridge; never: Zigbee frames, zigbee2mqtt topics).

What the bridge uses from below. Everything here already exists:

| Need | API |
|---|---|
| events | `App::subscribe("matter")`, via `Extensions::spawn` |
| devices, names, options | `app.zigbee().read(..)` for records, `App::friendly_name`, `App::device_settings` |
| exposes | `Definition::exposes_with_linkquality(Some(&dev), &options)` (what `homeassistant/publish.rs` calls) |
| state | `App::state(EntityId)` |
| commands | `App::set_on(ieee, endpoint, values)`, `App::set_group(id, values)` |
| settings | `ExtensionCx::settings()` |
| spawning, stopping | the extension's `Tasks` |

The exposes walk (`features`, `endpoint`, `access`, `value_on` / `value_off`, the light / cover /
lock / climate composites) is the same one that `homeassistant/discovery/` does. If both need a
helper that reads exposes (for example "this light's color modes" or "the endpoint name of this
expose"), it moves to `devices::exposes`, so the two crates don't each keep a copy (CLAUDE.md
section 2).

## 5. Threads and channels

The runtime has one thread (CLAUDE.md section 5), and the adapter's acknowledgements time out
within about a second. Matter's session setup does elliptic curve work, SPAKE2+ for PASE and
ECDSA / ECDH for CASE, which takes tens to hundreds of milliseconds on a Pi Zero. rs-matter also
runs on its own executor (`futures_lite::block_on`, `async-io` sockets), and its storage writes
synchronously. So the stack runs on **its own OS thread**:

```
 tokio thread (App, extensions)                  matter thread (rs-matter)
 ───────────────────────────────                 ─────────────────────────
 Matter extension                                stack::run
   events (App::subscribe)                         node + MetaData (from the model)
   map:: exposes → Parts      ── ToStack ──────▶   attribute mirror, change notifications
   map:: state → Update          (Add, Remove,      subscriptions / reports
                                  Relabel, Update,  storage (data/matter/, blocking is fine here)
                                  Reachable, Stop)
   App::set_on / set_group   ◀── FromStack ─────   cluster handlers (invoke / write)
   reply (Ok / error)        ── oneshot ───────▶    → Matter status code
```

* The channels are `tokio::sync::mpsc` and `oneshot`. They work from any executor, so the matter
  thread awaits them with no tokio runtime and no new dependency.
* **The thread keeps a mirror** of each endpoint's attribute values, written only by `ToStack`
  messages. Reads and subscriptions are answered from it, without crossing back to tokio.
* **A command waits for `set_on`.** The handler sends `FromStack::Command` with a `oneshot` and
  awaits the result. Then the controller gets `SUCCESS` or `FAILURE` and doesn't time out. The
  wait is bounded, because Matter invokes time out on the controller's side; on timeout it answers
  `FAILURE`, and the command keeps running.
* **Shutdown.** When the extension's task is cancelled (`Running::stop`), it sends `Stop`, then
  joins the thread through `spawn_blocking`. The thread is the one untracked task, as the
  adapter's are. It ends when told to, so `stop` still waits for it.
* No lock is held across the channel. The extension reads `App` (`read`, `state`), drops the
  guard, then sends.

## 6. Endpoints

**What becomes a bridged device.** A device is bridged when all of these hold:

* it has a definition and has finished its interview;
* it isn't the coordinator;
* it isn't disabled, and its `matter` device option isn't `false`;
* at least one of its exposes maps to Matter.

A device with no expose that maps is skipped, with one `info` line naming it and its expose types.

**Endpoint shape.**

* If every Matter-mapped expose has no `endpoint`, or all have the same one, the device is a
  single endpoint. That endpoint carries the Bridged Node device type plus the device types of its
  functions, for example Temperature Sensor + Humidity Sensor + Power Source.
* If the exposes name several Zigbee endpoints (`l1`, `l2`, `left`, `right`), the device becomes a
  Bridged Node endpoint with one child endpoint per Zigbee endpoint, listed in its Descriptor
  `PartsList`. Each child gets the cluster set of its exposes.
* `action` gets one Generic Switch child per button (section 7).

matterbridge-zigbee2mqtt uses the same shape, and Apple Home and Google Home handle it. Phase 1
checks whether a single endpoint may carry several sensor device types in each ecosystem. If one
refuses, sensors move to children like the multi-endpoint case.

**Stable IDs.** Controllers key rooms, names and automations by endpoint ID. The Matter spec also
requires that a bridge doesn't reuse an endpoint ID for a different device until the 16-bit
space wraps around. `ids.rs` therefore keeps a persistent map of `(EntityId, part key) →
EndpointId` and a high-water mark, in `data/matter/endpoints.json` (written with
`FileWrite::write_async`). A device that is re-interviewed with the same shape keeps its IDs. A
removed device's IDs are retired, never handed out again.

**Changes of shape.** A device's exposes can change: a new definition after an update, a device
option such as `color_sync` or `simulated_brightness`, or a re-interview. The extension then
rebuilds the device's `Part`s and compares them with the old ones. Same keys: the device types
and attribute values update in place. Different: the changed parts are removed and added with new
IDs. Controllers handle a `PartsList` change, but they lose room assignments for removed
endpoints, so changes of shape are kept to real ones.

## 7. Mapping exposes to Matter

Values in the table: `→M` is a zigbee2mqtt state key turned into a Matter attribute, `←M` is a
Matter command or write turned into a `set` payload. Scaling follows the Matter spec and
matterbridge-zigbee2mqtt's implementation. Each row gets unit tests whose values come from those
two sources.

| zigbee2mqtt expose | Matter device type | Clusters, attributes and conversions |
|---|---|---|
| `light` (state) | On/Off Light | OnOff: `state` ↔ `OnOff`; `On` / `Off` / `Toggle` → `{"state": "ON" / "OFF" / "TOGGLE"}` |
| `light` + `brightness` | Dimmable Light | LevelControl: `brightness` 0–254 ↔ `CurrentLevel` 1–254 (0 clamped to 1); `MoveToLevel(WithOnOff)` → `brightness` + `transition` (Matter tenths of a second → seconds); `Move` / `Step` / `Stop` → `brightness_move` / `brightness_step` / `brightness_move: "stop"` |
| `light` + `color_temp` | Color Temperature Light | ColorControl: `color_temp` mireds ↔ `ColorTemperatureMireds`, with `ColorTempPhysicalMin/MaxMireds` from the expose's `value_min` / `value_max` |
| `light` + `color_xy` / `color_hs` | Extended Color Light | ColorControl: `color.x/y` ↔ `CurrentX/Y` (×65536, clamped to 65279); `color.hue/saturation` ↔ `CurrentHue` (0–360 → 0–254) / `CurrentSaturation` (0–100 → 0–254); `ColorMode` from `color_mode`. Apple Home sends hue / saturation only, so an xy-only light converts HS → xy in `map/light.rs` |
| `switch` (state) | On/Off Plug-in Unit | OnOff, as for lights |
| `cover` | Window Covering | WindowCovering: `position` 0–100 (100 = open) ↔ `CurrentPositionLiftPercent100ths` = (100 − position) × 100 (Matter: 0 = open); `tilt` likewise for tilt; `UpOrOpen` / `DownOrClose` / `StopMotion` → `{"state": "OPEN" / "CLOSE" / "STOP"}`; `GoToLiftPercentage` → `position`; a cover without `position` gets only the open / close / stop feature |
| `lock` | Door Lock | DoorLock: `state` `LOCK` / `UNLOCK` ↔ `LockState` Locked / Unlocked (`lock_state` `not_fully_locked` → NotFullyLocked); `LockDoor` / `UnlockDoor` → `{"state": "LOCK" / "UNLOCK"}`; no PIN credentials over Matter in this plan |
| `climate` | Thermostat | Thermostat: `local_temperature` → `LocalTemperature` (×100); `occupied_heating_setpoint` / `occupied_cooling_setpoint` ↔ setpoints (×100), writable; `system_mode` `off` / `heat` / `cool` / `auto` ↔ `SystemMode`; `running_state` → `ThermostatRunningState`; limits from `value_min` / `value_max` |
| `fan` | Fan | FanControl: `fan_mode` ↔ `FanMode`; `fan_state` → OnOff |
| `temperature` | Temperature Sensor | TemperatureMeasurement: °C × 100 |
| `humidity` | Humidity Sensor | RelativeHumidityMeasurement: % × 100 |
| `pressure` | Pressure Sensor | PressureMeasurement: hPa (= 0.1 kPa, Matter's unit) |
| `illuminance` | Light Sensor | IlluminanceMeasurement: 10000 × log10(lux) + 1, 0 for 0 lux |
| `occupancy`, `presence` | Occupancy Sensor | OccupancySensing: `Occupancy` bit 0 |
| `contact` | Contact Sensor | BooleanState: `StateValue` = `contact` (true = closed in both) |
| `water_leak` | Water Leak Detector | BooleanState: `StateValue` = `water_leak` |
| `smoke`, `carbon_monoxide` | Smoke CO Alarm | SmokeCoAlarm: `SmokeState` / `COState` Normal / Critical |
| `battery`, `battery_low`, `voltage` | Power Source (on the device endpoint) | PowerSource: `BatPercentRemaining` = battery × 2; `BatChargeLevel` OK / Warning (< 40 %) / Critical (< 20 %, or `battery_low`); `BatVoltage` mV |
| `power`, `voltage`, `current`, `energy` | Electrical Sensor | ElectricalPowerMeasurement (mW, mV, mA), ElectricalEnergyMeasurement (mWh) |
| `action` | Generic Switch, one per button | Switch events: `single` → `InitialPress` + `ShortRelease` + `MultiPressComplete(1)`, `double` → `MultiPressComplete(2)`, `hold` → `LongPress`, `release` → `LongRelease`; a `<button>_<action>` value goes to that button's child. Values that don't fit (rotation, scene numbers) are not mapped |
| anything else (`numeric`, `enum`, `binary`, `text`, `composite` settings) | none | not exposed; Matter has no generic entity type |

Rules that apply across rows:

* **Access.** An expose without the `set` bit is read-only in Matter. A command for it answers
  `UNSUPPORTED_COMMAND`, without calling `set_on`.
* **Endpoint.** A command on a child endpoint calls `set_on(ieee, Some(<zigbee endpoint name>),
  ..)`, so the payload keys get the same `_l1` suffix that MQTT `set` gets.
* **Missing state.** Until the cache has a value, the attribute is `null` where the cluster allows
  it, and a neutral value otherwise (`OnOff` false, `CurrentLevel` 1). It is not omitted.
* **Unit options.** Device options that change published units (`temperature_precision`, the
  calibrations) already apply before the state reaches the cache. Matter sees what MQTT sees.

**Groups** (optional, setting `matter.groups`). A group whose members expose `light`, `switch` or
`cover` becomes a bridged device with the merged features of its members, as
`homeassistant/discovery::group_exposes_to_config` computes them. Its commands go through
`App::set_group`, and its state comes from `AppEvent::GroupStateChanged`. Matter's own Groups
cluster (group casts from the controller) is not mapped to Zigbee groups.

## 8. Data flow

| Event (`App::subscribe`) | Action in the extension |
|---|---|
| start | build the `Bridged` model of every eligible device and group; send `Add` for each before the stack starts announcing, so the first commissioning sees everything |
| `CoreEvent::Interview { status: successful }`, `DeviceJoined` of a known device | (re)build its model; `Add`, or a change of shape (section 6) |
| `CoreEvent::DeviceLeft`, `AppEvent::DeviceRemoved` | `Remove`; retire its IDs |
| `AppEvent::DeviceRenamed`, `GroupRenamed` | `Relabel` (`NodeLabel`) |
| `AppEvent::StateChanged { ieee, state }` | `map::` state → `Update` of the changed attributes only; values equal to the mirror are dropped before sending |
| `AppEvent::GroupStateChanged` | the same, for the group's part |
| `AppEvent::Availability { entity, online }` | `Reachable` (and the `ReachableChanged` event) |
| `GroupRemoved`, `Changed` notices for members or options | remove or rebuild the group / device |
| settings change (`cx.settings().changed()`) | nothing live: `matter.*` is `#[restart]` |
| `FromStack::Command` | `App::set_on` / `set_group`; answer the `oneshot` with the result (a `CoreError` becomes `FAILURE`, logged with zigbee2mqtt's `set` error text as MQTT does) |

The state that a `set` produces comes back as `StateChanged`, as it does for MQTT. Controllers see
the result of their command through the normal report, including the optimistic state that
converters publish.

The bounded event queue (CLAUDE.md section 4) can drop to "latest state per entity" when the
extension falls behind. That is correct for the mirror, which only needs the latest values. The
structural events (`Interview`, `DeviceRemoved`, ..) are in the class that is never coalesced.

## 9. Commissioning, settings and storage

**Settings** (`crates/app/src/config/settings.rs`). A `matter` section, `false` or an object
(`bool_or_object` + `Toggle`, like `homeassistant`):

```yaml
matter:
  port: 5540            # UDP port
  passcode: 20202021    # optional; generated at first start and kept in data/matter/ when absent
  discriminator: 3840   # optional; generated likewise
  groups: false         # bridge groups too
  interface: eth0       # optional; the interface mDNS announces on (default: all)
```

* Every field is `#[restart]` and `#[derive(EnvOverride)]` (`ZIGBEE2MQTT_CONFIG_MATTER_PORT`, ..).
* The passcode is validated against the spec's invalid values (00000000, 11111111, …, 12345678,
  87654321).
* Per-device and per-group option `matter: false` leaves an entity out, like zigbee2mqtt's
  per-device `homeassistant` option.

**Pairing codes.**

* At start, and whenever the bridge has no fabric, the log shows the manual pairing code, the QR
  payload (`MT:...`) and a QR code drawn in text, as matterbridge does.
* The same values are in `data/matter/pairing.json` for tools and the frontend.
* After the first fabric, the log line becomes "commissioned to N fabrics". A new commissioning
  window for another controller is opened from a controller that is already paired (all major
  ecosystems offer "share" / "pair with another app"), or on request (section 14).

**Storage** (`data/matter/`, next to `database.db`):

* rs-matter's key / value store: fabrics, ACLs, the session counters, the commissioning state.
  It is written by the matter thread with blocking I/O, which is allowed there (section 5).
* `endpoints.json`: the endpoint ID map (section 6).
* `pairing.json`.

The coordinator backup and zigbee2mqtt's `data/` backup advice cover the folder. Losing it means
re-commissioning every controller.

**Network.**

* Matter needs IPv6 link-local addresses and mDNS on the LAN. Docker needs `network_mode: host`,
  as matterbridge does. The README and the compose example say so.
* Without IPv6, or when mDNS can't bind (port 5353 taken by a non-sharing responder), the
  extension logs the reason once and stops. Zigbee and MQTT keep running.

**Identity.**

* Vendor ID 0xFFF1 and product ID 0x8000 (the spec's test IDs), with rs-matter's test device
  attestation certificates, as every uncertified bridge uses.
* `VendorName` "zigbee2mqtt-rs" and `ProductName` "Zigbee bridge"; `SoftwareVersion` is the crate
  version.

## 10. Testing

* **Unit tests of `map/`**, one per table row of section 7: exposes JSON in, `Part` out; state
  in, attribute values out; command in, `set` payload out. Inputs are real exposes from
  `crates/devices/definitions/` definitions, such as a Hue color bulb, an Aqara sensor, a Tuya TRV, a Yale lock and a
  two-gang switch. The expected values come from the Matter spec and from
  matterbridge-zigbee2mqtt's mapping, not from our output (CLAUDE.md section 8).
* **Unit tests of `ids.rs`:** stability across restarts, no reuse after removal, wraparound.
* **The extension with a fake stack.** `stack::` sits behind a small trait (`send(ToStack)`,
  `commands()`). A test runs the extension on `controller_with(..)` (`crates/app/src/test_support.rs`)
  with a recording stack. It joins a device, changes state, renames and removes it, sends a
  command, and checks the messages and the `set_on` it causes.
* **End to end with a real controller** (opt-in, like the `bridge-snapshots` harness).
  `chip-tool` (connectedhomeip) or a matter.js controller script commissions the running bridge
  on localhost. It reads the `PartsList` and attributes, toggles a simulated light on the
  simulated coordinator (`adapter::test_support`), subscribes and checks the report. It runs in CI
  where Node or chip-tool is available, and is skipped otherwise.
* **Manual matrix** before a release: Apple Home, Google Home (developer project for the test
  vendor ID), Alexa, SmartThings, Home Assistant. For each, check commission, rename, the device
  types shown, control and reports, and remove. The results go into a table in the README.

## 11. Phases

Estimates are for one developer who knows this codebase and has no Matter experience. Phase 1
decides whether the rest goes ahead.

| Phase | Work | Estimate | Done when |
|---|---|---|---|
| 1. Spike | rs-matter in a throwaway binary: a node built at run time with an Aggregator, an On/Off Light and a Temperature Sensor; add and remove a bridged node while commissioned; sensors sharing an endpoint | 1 week | Apple Home and Home Assistant commission it, see an added device, drop a removed one. **Go / no-go** |
| 2. Stack | `crates/matter` with `stack/`: the thread, channels, storage, mDNS, pairing codes, settings section, Cargo feature, runtime wiring, shutdown | 1–2 weeks | an empty bridge commissions and survives restarts without re-pairing |
| 3. Dynamic endpoints | runtime `MetaData`, Bridged Device Basic Information (NodeLabel, Reachable, UniqueID), `ids.rs`, add / remove / relabel / change of shape, the attribute mirror and change notifications | 2–3 weeks | devices appear, disappear and rename live in every ecosystem of the matrix |
| 4. Lights, switches, sensors | `map/light.rs`, `switch.rs`, `sensor.rs`, `power.rs` (battery); the handlers for OnOff, LevelControl, ColorControl (including HS ↔ xy), the measurement clusters, BooleanState, OccupancySensing, PowerSource | 2 weeks | the bulk of a typical network is usable |
| 5. The rest | covers, locks, thermostats, fans, smoke / CO, electrical measurement, Generic Switch events for `action` | 2–3 weeks | the table of section 7 is complete |
| 6. Groups and finish | groups, per-entity `matter` option, the opt-in controller test, the manual matrix, README / docs, CLAUDE.md layer line | 1–2 weeks | released behind the feature, documented |

Total: **9–13 weeks**. Phases 4 and 5 can ship separately: a bridge with lights, switches and
sensors is already useful.

## 12. Alternatives

* **matterbridge-zigbee2mqtt over our MQTT** (option A). It already works if our topics match
  zigbee2mqtt's:
  * the retained `bridge/state`, `bridge/info`, `bridge/devices` and `bridge/groups`;
  * `bridge/event` `device_interview`;
  * the `rename` / `remove` responses;
  * `/set`, `/get`.

  The bridge snapshot tests already pin most of this, so the cost is about 2–4 days of checking
  and fixing. The price is a second runtime (Node ≥ 22.13) with its own memory use, and a
  dependency on MQTT. Recommended until this plan lands, and documented in the README either way.
* **A Node sidecar written by us**, on matter.js and talking to this process over a socket. It
  has the costs of option A, plus our own code to maintain, and gains nothing over
  matterbridge-zigbee2mqtt.
* **Linking the C++ SDK (connectedhomeip)** through FFI. It has the most complete clusters and is
  what certified bridges use. The build is very heavy (GN / Ninja, a large tree of submodules), which
  makes cross-compiling for arm64 impractical, and the code needs a large `unsafe` surface.
  Rejected.
* **Contributing what we need to rs-matter instead of keeping it here.** The cluster handlers,
  runtime `MetaData` and the Bridged Device Basic Information handler are generic and fit
  upstream. Phase 3 and later should offer them upstream. Our code stays the fallback
  until a release has them.

## 13. Risks

| Risk | Effect | Mitigation |
|---|---|---|
| rs-matter's API changes (it says "not stable") | upgrade work at each release | one pinned version; rs-matter types only in `stack/` |
| dynamic endpoints harder than they look (`'static` node data, `PartsList` notifications) | phase 3 grows, or a patched rs-matter is needed | phase 1 tests exactly this before committing; contribute upstream |
| a cluster handler or event rs-matter lacks, or gets wrong | phase 4–5 grow; an ecosystem rejects a device type | write the handler in `stack/`; drop the row from section 7 if an ecosystem misbehaves |
| ecosystems differ (Apple wants HS, Google limits bridged device types, Alexa ignores some) | a device works in one controller and not another | the manual matrix; per-ecosystem quirks copied from matterbridge-zigbee2mqtt, which has met most of them |
| test vendor ID and certificates | "uncertified accessory" warnings; Google Home needs a developer project; a controller may block test IDs in future | the same as every open-source bridge today; documented; certification is out of scope |
| new dependencies (rs-matter and its crypto backend, `rand`, mDNS) | binary size, audit surface, build time on arm64 | the user decides; an opt-in Cargo feature; size measured in phase 1 |
| IPv6 / mDNS on the user's network (Docker bridge mode, VLANs, a second mDNS responder) | the bridge can't be found | `network_mode: host` in docs; a clear log line; the `interface` setting |
| the single-thread rule | Matter's crypto starves the adapter's ACKs | the stack on its own thread (section 5) |

## 14. Open questions

* **`configuration.yaml` compatibility.** zigbee2mqtt doesn't know a `matter` key. A file with
  one must still load in zigbee2mqtt (does its schema reject unknown top-level keys?), and
  `bridge/info`'s `config_schema` must still match the snapshot fixtures. Either the key is left
  out of the published schema, or the fixtures get a documented exception.
* **Frontend.** Should the pairing code show in the frontend? The frontend is zigbee2mqtt's own
  and won't show a new field. A retained `bridge/matter` topic (published by `crates/api` from
  `pairing.json`) is an option, outside zigbee2mqtt's API.
* **A request to open a commissioning window, and to remove a fabric,** without a restart:
  `bridge/request/matter/commission`? It is the same question of adding non-zigbee2mqtt requests
  to `crates/api`.
* **Default for groups.** Groups are off by default in this plan. Home Assistant users often want
  them; Apple Home users often prefer rooms.
* **Lock PIN codes over Matter** (DoorLock users and credentials). They are out of this plan.
  They map to the `pin_code` expose and the `users` / `pin_code_count` work of the B4 lock
  batch, if users ask.
* **Which version of rs-matter to pin.** 0.5.1, or the git head, if phase 1 needs fixes that
  aren't released yet.
