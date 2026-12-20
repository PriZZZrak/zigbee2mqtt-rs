# zigbee2mqtt-rs-sim

A simulated Zigbee coordinator with a network of simulated devices behind it, for testing a Zigbee
host without hardware. The host talks to it over any byte stream, a TCP connection included, in
the serial protocol of a real stick:

| `SimNcp` | Plays | Protocol |
|---|---|---|
| `Ezsp { protocol }` | Silicon Labs EmberZNet: 6.7 (protocol 8), 7.4 (13), 8.x (14 to 19) | EZSP over ASH |
| `Znp { product }` | Texas Instruments Z-Stack: 3.x.0 (1, e.g. CC2652) or 3.0.x (2, e.g. CC2531) | MT |
| `Deconz` | dresden elektronik ConBee II | deCONZ serial protocol |

Published as `zigbee2mqtt-rs-sim`: a fork of
[zigbee-sim](https://github.com/pulzar-net/zigbee-bridge) 0.5.0 by Pulzar LLC, maintained in the
[zigbee2mqtt-rs](https://github.com/founek2/zigbee2mqtt-rs) workspace (`crates/sim/`). The library
is still called `zigbee_sim`.

> [!WARNING]
> This crate is internal to [zigbee2mqtt-rs](https://github.com/founek2/zigbee2mqtt-rs) and is
> published only as a part of it. Its API can have breaking changes in any release, and its
> versions do not follow semantic versioning. Don't depend on it directly; use zigbee2mqtt-rs.

## In a test

```rust
use zigbee_primitives::Ieee;
use zigbee_sim::{Fault, SimConfig, SimDevice, SimNcp, Simulator};

async fn a_lamp_that_misses_a_frame() {
    let lamp = Ieee(0x0012_4b00_0000_0001);
    let sim = Simulator::new(SimConfig {
        ncp: SimNcp::Znp { product: 1 },
        devices: vec![SimDevice::light(lamp)],
        ..SimConfig::default()
    });

    let (host, stick) = tokio::io::duplex(4096);
    let serving = sim.clone();
    tokio::spawn(async move { serving.serve(stick).await });

    // give `host` to the program under test and open the network: the lamp joins
    drop(host);

    sim.inject(Fault::Lost.to(lamp));
    // the next frame to the lamp isn't acknowledged
    assert!(sim.snapshot().received.is_empty());
}
```

* **Devices:** `SimDevice` has ready-made ones (`light`, `plug`, `cover`, `thermostat`,
  `temperature_humidity_sensor`, `contact_sensor`, `remote`, `tuya`). Others are put together from
  `SimEndpoint`s; `on_command` answers a manufacturer's commands.
* **What happens to them:** `set_attribute`, `set_zone_status`, `set_datapoint`, `send_command`
  (a button press), `send_from` and `send_to_group` (a frame of your own), `sleep` and `wake`, `power_off` and `power_on`, `rejoin`, `leave`.
* **What goes wrong:** `inject` a `Fault` (a lost frame, a lost or late answer, an error status, a
  busy stick), or `disconnect` the stick.
* **What to check:** `snapshot` (the stored network, joined devices, bindings, reporting, groups,
  every frame the coordinator sent) and `attribute`.

The state belongs to the `Simulator`, not to a connection. Serving it again is the same stick after
a restart of the host. Time is Tokio's, so a test on a paused clock takes no real time.

## As a program

```sh
cargo run -p zigbee2mqtt-rs-sim -- --ncp znp --devices light,plug,th --report-every 30
```

It listens on `127.0.0.1:9999` (`--listen`), so the host's serial port is `tcp://127.0.0.1:9999`.
`--ncp` is `ezsp` (the default), `znp` or `deconz`, and `--protocol` picks another EZSP version. The devices
are any of `th`, `plug`, `door`, `light`, `cover` and `trv`; they join when the host opens the
network.

## What the fork adds

* Groups, scenes, bindings between devices and to groups, reporting by its configured intervals.
* Sleeping devices whose parent holds their frames, routers with devices behind them, losing power
  and rejoining with a new address, the neighbor and routing tables.
* Level, color, window covering, thermostat, door lock, Poll Control, Tuya datapoints, OTA
  downloads, install codes.
* Transitions and travel times: a value read while a lamp dims is the one it has at that moment.
* Injected faults, and commands a test answers itself.
* The parts of EZSP, MT and deCONZ that zigbee2mqtt-rs uses and the original refused.

How the protocols work, and which parts of them are simulated, is in
[`docs/`](https://github.com/founek2/zigbee2mqtt-rs/tree/main/crates/sim/docs).

License: MIT (see [LICENSE](https://github.com/founek2/zigbee2mqtt-rs/blob/main/crates/sim/LICENSE)).
