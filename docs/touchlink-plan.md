# Touchlink plan

Status: phases 1 to 4 built (December 2026), not yet tried on hardware. Ported from zigbee2mqtt 2.14.4 and
zigbee-herdsman 11.3.0 (`controller/touchlink.ts`, the adapters' `*InterPAN*` methods).

Touchlink (ZLL commissioning) talks to devices that are not on our network. Its frames are
inter-PAN frames: a MAC frame with a stub NWK header and a stub APS header, profile `0xc05e`,
cluster `touchlink` (`0x1000`), sent on whatever channel the device listens on. zigbee2mqtt
uses it to find Touchlink devices nearby, make one blink, and factory reset it, which is how a
Hue bulb paired to a Hue bridge is freed so it can join our network.

Contents:

1. [What zigbee2mqtt does](#1-what-zigbee2mqtt-does)
2. [Where the code goes](#2-where-the-code-goes)
3. [The adapter trait](#3-the-adapter-trait)
4. [EmberZNet](#4-emberznet)
5. [Z-Stack](#5-z-stack)
6. [deCONZ](#6-deconz)
7. [The core](#7-the-core)
8. [The bridge API](#8-the-bridge-api)
9. [Inter-PAN actions](#9-inter-pan-actions)
10. [Testing](#10-testing)
11. [Phases](#11-phases)
12. [Risks and open questions](#12-risks-and-open-questions)

## 1. What zigbee2mqtt does

Three bridge requests, all routed in zigbee2mqtt's `extension/bridge.ts`:

| Request | Payload | Response data | herdsman |
|---|---|---|---|
| `touchlink/scan` | anything | `{found: [{ieee_address, channel}]}` | `touchlink.scan()` |
| `touchlink/identify` | `{ieee_address, channel}` (else `Invalid payload`) | the payload's `{ieee_address, channel}` | `touchlink.identify(ieee, channel)` |
| `touchlink/factory_reset` | `{ieee_address, channel}`, or anything else for "the first device found" | `{ieee_address, channel}`, or `{}` | `factoryReset(ieee, channel)` / `factoryResetFirst()` |

The info log lines are `Start Touchlink scan` / `Finished Touchlink scan`, `Start Touchlink
identify of '<ieee>' on channel <n>`, `Start Touchlink factory reset of '<ieee>' on channel
<n>` / `Start Touchlink factory reset of first found device`, then `Successfully factory reset
device through Touchlink`. A reset that found nothing logs and answers `Failed to factory reset
device through Touchlink`.

herdsman's `Touchlink`:

* A lock: a second operation while one runs fails with `Touchlink operation already in
  progress`.
* Channels in the order `11, 15, 20, 25, 12, 13, 14, 16, 17, 18, 19, 21, 22, 23, 24, 26`.
* Three frames, all cluster specific, client to server, default response disabled, ZCL
  sequence number 0, with a random 32 bit `transactionID`:
  * `scanRequest {transactionID, zigbeeInformation: 4, touchlinkInformation: 18}`, broadcast;
  * `identifyRequest {transactionID, duration: 65535}`, to the device's IEEE address;
  * `resetToFactoryNew {transactionID}`, to the device's IEEE address.
* `scan`: on each channel, set the channel, broadcast a scan request and wait 500 ms for a
  `scanResponse`. The first answer counts: herdsman doesn't collect several per channel (its
  own TODO). A channel without an answer logs the warning `Scan request failed or was not
  answered: '<error>'`. Then restore the channel.
* `identify(ieee, channel)`: set the channel, scan request (the answer is waited for, its
  failure is the operation's), identify request, restore.
* `factoryReset(ieee, channel)`: like identify, then wait 2 s and send the reset.
* `factoryResetFirst()`: like scan, but the first channel that answers gets identify, a 2 s
  wait and the reset, and the scan stops there.
* Every operation restores the channel in a `finally`. `controller.stop()` restores it too if
  an operation is still running.

The adapter API under it is four methods: `setChannelInterPAN(channel)`,
`restoreChannelInterPAN()`, `sendZclFrameInterPANToIeeeAddr(frame, ieee)` and
`sendZclFrameInterPANBroadcast(frame, timeout, disableResponse)`, which returns the answer.
While in inter-PAN mode the EmberZNet and Z-Stack adapters refuse every other request
(`[INTERPAN MODE] Cannot execute non-InterPAN commands.` / `Cannot execute command, in
Inter-PAN mode`). The controller ignores incoming touchlink frames other than the ones a
waiter takes.

## 2. Where the code goes

| Layer | What |
|---|---|
| `crates/protocol` | Nothing new: herdsman's `touchlink` cluster (commands and responses) is already in the generated table (`protocol::zcl::specific`). |
| `crates/ezsp` | `sendRawMessage`, `setLogicalAndRadioChannel` and the `macFilterMatchMessageHandler` callback. |
| `crates/adapter` | Four `Adapter` methods, a new `AdapterEvent::InterPan`, the inter-PAN lock, the EmberZNet and Z-Stack implementations. |
| `crates/zigbee` | `touchlink.rs`: the herdsman `Touchlink` class as `Zigbee` methods, the lock, the waiter for scan responses, the restore on stop. |
| `crates/api` | `requests/touchlink.rs`: the three requests and their error texts; later the inter-PAN `action`s. |

Following CLAUDE.md, the adapters don't wait for answers. The response wait of
`sendZclFrameInterPANBroadcast` belongs in the core, through `Link` and the core's waiters, like
every other request.

## 3. The adapter trait

```rust
/// Something the coordinator received (new variant).
AdapterEvent::InterPan { source: Ieee, profile: u16, cluster: u16, lqi: u8, group: u16, data: Vec<u8> }

trait Adapter {
    /// herdsman `setChannelInterPAN`: inter-PAN mode on `channel`; other requests are refused
    /// until `restore_channel_inter_pan`.
    fn set_channel_inter_pan(&self, channel: u8) -> BoxFuture<'_, AdapterResult<()>>;
    /// herdsman `restoreChannelInterPAN`: back to the network's channel, after the family's
    /// settle pause (EmberZNet 1.5 s, Z-Stack 3 s).
    fn restore_channel_inter_pan(&self) -> BoxFuture<'_, AdapterResult<()>>;
    /// An inter-PAN frame to one IEEE address (profile 0xc05e).
    fn send_inter_pan_unicast<'a>(&'a self, to: Ieee, cluster: u16, zcl: &'a [u8]) -> BoxFuture<'a, AdapterResult<()>>;
    /// An inter-PAN broadcast (to 0xffff, PAN 0xffff).
    fn send_inter_pan_broadcast<'a>(&'a self, cluster: u16, zcl: &'a [u8]) -> BoxFuture<'a, AdapterResult<()>>;
}
```

Each method defaults to `AdapterError::Unsupported`, worded so that the published error is
herdsman's deCONZ text `not supported`.

**The inter-PAN lock lives in the adapter families,** as in herdsman: each family keeps a flag
and refuses `send_unicast`, `send_multicast`, `permit_join` and the rest with its own herdsman
text. The shared part (the flag, the check) goes in `crates/adapter/src/lib.rs`, not copied into
each family.

The other option is to hold the core's other requests in `Link` until the channel is restored:
they would then wait instead of failing. That is friendlier, but it differs from zigbee2mqtt
(see [question 3](#12-risks-and-open-questions)).

## 4. EmberZNet

In `crates/ezsp`, our own crate:

* `SetLogicalAndRadioChannel` (frame id `0x00b9`): `radio_channel: u8` → `SlStatus`.
* `SendRawMessage`: frame id `0x0051` from EZSP 14 on, `0x0096` before. It carries
  `message_contents` (a payload), `priority: u8` and `use_cca: bool`, and returns `SlStatus`.
  The version decides the ID, as for the other commands that moved.
* The callback `MacFilterMatchMessageHandler` (`0x0046`) has three layouts:
  * before EZSP 8: an index, a type, `lastHopLqi`, `lastHopRssi`, a payload;
  * before EZSP 18 (`0x12`): an index, a type, `EmberRxPacketInfo`, a payload;
  * from 18 on: a `u16` filter value, a type, `EmberRxPacketInfo`, a payload.

  It becomes a typed `Callback` variant instead of `Unknown`.

In `crates/adapter/src/ezsp/`, a new `interpan.rs`:

* **Frame building** follows herdsman's `sendZclFrameInterPANToIeeeAddr` / `…Broadcast`:
  * MAC frame control `LONG_DEST_FRAME_CONTROL | MAC_ACK_REQUIRED` (unicast) or
    `SHORT_DEST_FRAME_CONTROL` (broadcast);
  * sequence 0, destination PAN `0xffff`, destination (IEEE, or `0xfffd`, herdsman's
    `BroadcastAddress.SLEEPY`), our PAN ID and EUI64 (cached at startup);
  * stub NWK frame control `0x000b`, then the APS frame control
    (`UNICAST` / `BROADCAST | 0x03`), cluster and profile `0xc05e`, then the ZCL frame;
  * at most 125 bytes (`MAXIMUM_INTERPAN_LENGTH`).
* **Parsing incoming frames** follows herdsman's `ezspMacFilterMatchMessageHandler`, with all its
  checks. A touchlink frame becomes an `AdapterEvent::InterPan`.
* **Restoring the channel** goes back to the configured channel (`channelList[0]`), then pauses
  1.5 s (`QUEUE_NETWORK_DOWN_DEFER_MSEC`).
* **The simulated NCP** (`adapter::test_support`) gets the three frames, so the sim tests can
  answer a scan.

## 5. Z-Stack

Z-Stack sends inter-PAN frames with `AF_DATA_REQUEST_EXT` from endpoint 12. Endpoint 12 is
already registered with profile `0xc05e` in `znp/startup`. Before sending, the adapter has to
switch the channel and register endpoint 12 for inter-PAN with `AF_INTER_PAN_CTL` (AF `0x10`).
Its commands:
* `{cmd: 1, data: [channel]}` sets the channel;
* `{cmd: 2, data: [12]}` registers the endpoint, once per run;
* `{cmd: 0}` restores the channel, followed by a 3 s pause.

**Blocker: `zigbee-znp` 0.4.2 has no `AF_INTER_PAN_CTL`.** It is a third-party crate (Pulzar LLC,
github.com/pulzar-net/zigbee-bridge), and its `Request` enum has no raw request to fall back on.
The options:
1. a pull request upstream adding `Request::AfInterPanCtl { cmd, data }`, then a version bump;
2. a fork or a vendored copy, which is a dependency decision;
3. a generic `Request::Raw { subsystem, command, data }` upstream, which would also cover later
   gaps.

The rest needs no change to the crate:
* A unicast is `AfDataRequestExt` with address mode 3 (64 bit), destination endpoint `0xfe`,
  destination PAN `0xffff`, source endpoint 12 and radius 30. A broadcast is the same with
  mode 2 and `0xffff`. Both wait for the data confirm, as `dataRequestExtended` does
  (10 s).
* Incoming: `forward` in `znp/mod.rs` drops messages from an IEEE-addressed source
  (`source == 0xfffe`) today. Those messages become `AdapterEvent::InterPan` when the cluster is
  `0x1000`. `IncomingMsg::source_ieee` already carries the address. Z-Stack doesn't report the
  profile; it is `0xc05e` since the frame came to endpoint 12.

## 6. deCONZ

herdsman's deCONZ adapter rejects all four methods with `not supported`. We do the same with
the trait's defaults. No work beyond a test.

## 7. The core

A new `crates/zigbee/src/touchlink.rs` holds herdsman's `Touchlink`:

```rust
impl Zigbee {
    pub async fn touchlink_scan(&self) -> CoreResult<Vec<TouchlinkDevice>>;          // {ieee, channel}
    pub async fn touchlink_identify(&self, ieee: Ieee, channel: u8) -> CoreResult<()>;
    pub async fn touchlink_factory_reset(&self, ieee: Ieee, channel: u8) -> CoreResult<bool>;
    pub async fn touchlink_factory_reset_first(&self) -> CoreResult<bool>;
}
```

* **The lock** is a flag in `Session`; the `Touchlink operation already in progress` error is a
  `CoreError` variant. Each operation takes the lock, and a guard type restores the channel and
  releases the lock on every path. A `Drop` guard can't run async code, so the restore is an
  explicit `finally` step, as in herdsman.
* **Frames** use the typed structs from `protocol::zcl::specific::touchlink`. The frame control
  and ZCL sequence number 0 come from herdsman's `Zcl.Frame.create(.., true, undefined, 0, ..)`.
  The transaction ID is random.
* **The scan response wait:** `Link` sends the broadcast, then the core waits on a new waiter key
  (cluster `0x1000`, frame type specific, command `scanResponse`) for 500 ms.
  `AdapterEvent::InterPan` is handled in `incoming/`: it resolves that waiter and is otherwise
  dropped, as herdsman's controller does. The answer gives `source: Ieee`.
* **Timing** comes from herdsman: 500 ms per channel and 2 s before the reset. With the
  restore, a scan takes about 10 – 12 s. Tests run on a paused clock.
* **Stopping:** `Running::stop` (zigbee2mqtt's order: herdsman's `controller.stop`) restores the
  channel when an operation is still running.
* The log lines (`Set InterPAN channel to '<n>'`, `Restore InterPAN channel`, the warnings)
  keep herdsman's text and levels.

## 8. The bridge API

The new file `crates/api/src/requests/touchlink.rs` routes three lines in `BRIDGE_REQUESTS`:

* `touchlink/scan`: any payload; the response is `{found: [{ieee_address, channel}]}`, with the
  IEEE address formatted as herdsman does (`0x` + 16 hex digits).
* `touchlink/identify`: `#[derive(Deserialize)] {ieee_address: String, channel: u8}`.
  * A payload that isn't an object, or lacks either field, is `Invalid payload`.
  * The response echoes both values as they were given.
  * The IEEE address goes to the adapter as zigbee2mqtt passes it (text). It is parsed with
    `Ieee::parse_exact`; a bad one is herdsman's error from the adapter.
* `touchlink/factory_reset`: with both fields, the targeted reset; otherwise
  `factory_reset_first`. `false` is the `ApiError` `Failed to factory reset device through
  Touchlink`.
* New `ApiError` variants, in the section for zigbee2mqtt's `bridge.ts`, with a line in their
  test.
* `docs/reference/api.md`: the three rows become ✔ / ✔ (EmberZNet and Z-Stack; deCONZ answers
  `not supported`). `docs/notes/unsupported-request.md` drops them from its list.
* An end-to-end case in `tests/websocket_api.rs` for the response shapes, on the simulated
  EmberZNet coordinator.

## 9. Inter-PAN actions

These are optional and can be a later phase. `bridge/request/action` already refuses both:

* `raw` with `interpan: true` (herdsman `sendRaw`):
  * defaults `clusterKey` to `touchlink`;
  * uses frame type specific, client to server, and disables the default response;
  * uses ZCL sequence number 0 and the given manufacturer code;
  * sends to `ieeeAddress`, or else broadcasts with `timeout` and `disableResponse`.
* `philips_hue_factory_reset` (herdsman-converters `converters/actions.ts`):
  * checks `extended_pan_id` (default: the network's) and `serial_numbers` (6 hex digits each);
  * takes the Touchlink lock;
  * on each scan channel, sends the custom cluster `manuSpecificPhilipsPairing`'s
    `hueResetRequest` (Signify manufacturer code, `disableResponse`), then waits 1 s;
  * restores the channel.

  The custom cluster (`ClusterHueTouchlink`) goes in `crates/protocol` next to herdsman's
  table, or in the action as a one-off definition. This needs `send_inter_pan_*` and the lock
  from phases 1 – 3.

## 10. Testing

* **Protocol:** the three touchlink frames, byte for byte, against herdsman's
  `Zcl.Frame.create(..).toBuffer()`, run in node with a fixed transaction ID.
* **EmberZNet:**
  * the inter-PAN header bytes against herdsman's buffalo output;
  * parsing of `macFilterMatchMessageHandler` in all three EZSP layouts, from captured or
    herdsman-built frames;
  * sim tests: a scan answered on channel 15, the restore, and refusal of other requests while
    locked.
* **Z-Stack:**
  * the `AF_INTER_PAN_CTL` and `AF_DATA_REQUEST_EXT` frames;
  * an IEEE-sourced `AF_INCOMING_MSG_EXT` becoming `InterPan`;
  * sim tests as above.
* **Core,** on a paused clock:
  * scan order and timing (16 × 500 ms plus the restore);
  * the first answer wins;
  * the lock error;
  * the restore after a failure in the middle and on stop;
  * the 2 s pause before the reset;
  * `factory_reset_first` stopping at the first answer.
* **API:** the payload checks and error texts, and the response shapes (unit tests plus one
  `websocket_api` case).
* **Hardware:** a real dongle of each family and a Touchlink device that isn't on our network (a
  Hue bulb, or any ZLL light). This can't be replaced by tests: radio channel switching and
  the NCP's inter-PAN filtering are only visible on real hardware.

## 11. Phases

| Phase | Work | Estimate |
|---|---|---|
| 1 | Adapter trait, `AdapterEvent::InterPan`, the lock, deCONZ's refusal; core `touchlink.rs` with the waiter, lock, restore and stop; the three bridge requests; tests on a fake adapter | 2 days |
| 2 | EmberZNet: the `crates/ezsp` commands and callback, frame building and parsing, the simulated NCP, sim tests | 1.5 days |
| 3 | Z-Stack: `AF_INTER_PAN_CTL` (after the dependency is resolved), send and receive, sim tests | 1 day, plus the upstream wait |
| 4 | Inter-PAN `raw` action and `philips_hue_factory_reset` | 1 day |
| 5 | Hardware verification (user) | |

Phase 1 can be built and tested against a fake adapter. Phases 2 and 3 are independent.

Done: phases 1 to 4: `philips_hue_factory_reset` (`Zigbee::touchlink_hue_reset`), and the raw
inter-PAN action (`RawDestination::InterPan`, its reply in the EmberZNet adapter's `ZclPayload`
shape).
Unlike herdsman-converters, it waits for the channel restore before it answers, so the next
Touchlink operation can't have its channel moved back under it. The simulators can't speak inter-PAN, so the adapters are tested byte by
byte instead of with sim tests: the EmberZNet MAC frames and their parsing
(`crates/adapter/src/ezsp/interpan/tests.rs`), the Z-Stack requests against a fake NCP
(`crates/adapter/src/znp/interpan/tests.rs`), and the core on a fake radio on a paused clock
(`crates/zigbee/src/touchlink/tests.rs`).

## 12. Risks and open questions

1. **The `zigbee-znp` dependency:** decided: vendored as `crates/znp` (`zigbee2mqtt-rs-znp`,
   lib name `zigbee_znp`), with `AF_INTER_PAN_CTL` added.
2. **EmberZNet receiving inter-PAN frames:** herdsman configures no MAC passthrough or filter
   and relies on the NCP's defaults delivering `macFilterMatchMessageHandler`. This is untested
   here until we have hardware. If firmware needs a passthrough flag, we add it the same way
   herdsman would.
3. **Other requests during an operation:** decided: as zigbee2mqtt, the adapters refuse them
   with herdsman's texts, so availability pings, OTA and `/set` fail for about 10 s during a
   scan.
4. **One answer per channel:** herdsman reports at most one device per channel. We keep that
   (it is zigbee2mqtt's observable behaviour); collecting several would be an improvement to
   agree on separately.
5. **Channel switching while devices talk to us:** the coordinator is off its network channel
   for the duration. Frames sent to it then are lost, as with zigbee2mqtt. Worth a line in the
   docs.
