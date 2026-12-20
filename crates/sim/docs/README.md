# How the simulator works

The simulator is built in three layers. Each follows a different source.

| Layer | Code | Follows | Notes |
|---|---|---|---|
| The serial protocol of a stick | `src/ezsp/`, `src/znp/`, `src/deconz/` | the vendor's document, and what zigbee-herdsman's adapter for it expects | [ash.md](ash.md), [ezsp.md](ezsp.md), [mt.md](mt.md), [deconz.md](deconz.md) |
| The network: who hears a frame, and when | `src/mesh/` | the Zigbee specification | [network.md](network.md) |
| A device: what it answers and does | `src/device/` | the Zigbee device profile (ZDO) and cluster library (ZCL) | [devices.md](devices.md) |

A serial protocol only translates: a command of the host becomes a call into the network, and what
happens in the network becomes the callbacks or indications of that protocol. A device behaves the
same behind every stick.

Two rules keep the simulator useful as a test:

* **It doesn't share code with what it tests.** Frames are encoded by the `zigbee-ash`, `zigbee-ezsp`,
  `zigbee-deconz`, `zigbee-zcl` and `zigbee-zdo` crates of
  [zigbee-bridge](https://github.com/pulzar-net/zigbee-bridge), not by zigbee2mqtt-rs's own
  `protocol` crate. A mistake in one encoder isn't cancelled out by the same mistake in the other.
  The exceptions are MT and deCONZ: the adapters use the same crates for their frames
  (`zigbee2mqtt-rs-znp`, `zigbee-deconz`), so a wrong layout in one of those goes unnoticed.
* **It refuses what it doesn't know.** An unknown command gets the error the real firmware gives, not
  a made-up success.

Where the documents leave a question open, the order is: what zigbee-herdsman relies on, then what
was seen on real hardware. The code says so where that is the case.

## Not simulated

* Touchlink and other inter-PAN frames.
* Green Power devices.
* Source routing, route discovery, congestion and frame loss by chance. A frame is lost only when a
  test asks for it.
* Encryption on the air. Keys are stored, compared when a device joins, and read back for backups.
* Firmware updates of the stick itself.
* An MQTT broker.

## Sources

The documents belong to their publishers, so these notes are summaries in our own words.

| Protocol | Document |
|---|---|
| ASH | Silicon Labs UG101, [UART Gateway Protocol Reference](https://docs.silabs.com/zigbee/9.0.0/uart-gateway-protocol-reference/) ([PDF](https://www.silabs.com/documents/public/user-guides/ug101-uart-gateway-protocol-reference.pdf)) |
| EZSP | Silicon Labs [EZSP Reference Guide](https://docs.silabs.com/zigbee/8.2.2/sisdk-ezsp-reference-guide/) for EmberZNet 8, and UG100 for earlier versions ([PDF](https://www.silabs.com/documents/public/user-guides/ug100-ezsp-reference-guide.pdf)) |
| MT | Texas Instruments SWRA198, [Z-Stack Monitor and Test API](https://software-dl.ti.com/simplelink/esd/simplelink_cc13x2_26x2_sdk/5.20.00.52/exports/docs/zigbee/Z-Stack%20Monitor%20and%20Test%20API.pdf), revision 1.178 |
| deCONZ | dresden elektronik [deCONZ Serial Protocol](https://deconz.phoscon.de/raspbian/deCONZ-Serial-Protocol-en.pdf), version 1.22 ([repository](https://github.com/dresden-elektronik/deconz-serial-protocol)) |
| Zigbee network, ZDO | Connectivity Standards Alliance 05-3474-23, [Zigbee Specification](https://csa-iot.org/wp-content/uploads/2023/04/05-3474-23-csg-zigbee-specification-compressed.pdf), revision 23 |
| ZCL | Connectivity Standards Alliance 07-5123, Zigbee Cluster Library, [on request](https://csa-iot.org/developer-resource/specifications-download-request/) |
| The host's side of all of them | [zigbee-herdsman](https://github.com/Koenkk/zigbee-herdsman): `src/adapter/` for the sticks, `src/zspec/` for ZDO and ZCL |
