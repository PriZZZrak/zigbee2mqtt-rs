# zigbee-znp

Texas Instruments Z-Stack ZNP: the Monitor and Test (MT) serial protocol
that Z-Stack coordinator firmware speaks, for Z-Stack 3.0.x (CC2530,
CC2531) and 3.x.0 (CC13x2, CC26x2, CC2652).

Published as `zigbee2mqtt-rs-znp`: a patched fork of
[zigbee-znp](https://github.com/pulzar-net/zigbee-bridge) 0.4.2 by Pulzar LLC, maintained in the
[zigbee2mqtt-rs](https://github.com/founek2/zigbee2mqtt-rs) workspace (`crates/znp/`). The fork
adds what zigbee2mqtt-rs needs beyond the original (`AF_INTER_PAN_CTL` for Touchlink).

> [!WARNING]
> This crate is internal to [zigbee2mqtt-rs](https://github.com/founek2/zigbee2mqtt-rs) and is
> published only as a part of it. Its API can have breaking changes in any release, and its
> versions do not follow semantic versioning. Don't depend on it directly; use zigbee2mqtt-rs.

- `frame`: MT frames and a streaming decoder.
- `message`: the requests a host sends and the indications the NCP
  sends, typed in both directions.
- `client` (feature `client`): an async client.

License: MIT (see [LICENSE](LICENSE)).
