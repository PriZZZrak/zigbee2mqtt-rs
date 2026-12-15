---
description: "Zigbee coordinators supported by zigbee2mqtt-rs: EmberZNet (EZSP 13 to 19, e.g. Sonoff ZBDongle-E), Texas Instruments Z-Stack (CC2652, Sonoff ZBDongle-P) and dresden elektronik deCONZ (ConBee, RaspBee)."
---

# Coordinators

- EmberZNet, fw 7.4.x or newer (EZSP v13+), e.g. Sonoff ZBDongle-E: `serial.adapter: ember` (the default),
  software flow control. Tested on hardware with EmberZNet 7.4.1 (EZSP v13), 8.0.X/8.2.X (EZSP v14/v18) and 9.1.X (EZSP v19).
- Texas Instruments Z-Stack 3.x.0 / 3.0.x, e.g. CC2652P / CC2652R / CC1352P (Sonoff ZBDongle-P, SMLIGHT,
  Electrolama): `serial.adapter: zstack`. Not yet tested on hardware, see the known gaps below.
- dresden elektronik deCONZ firmware: ConBee, ConBee II, ConBee III, RaspBee, RaspBee II: `serial.adapter: deconz`
  (ConBee II and III use `baudrate: 115200`). Not yet tested on hardware.
- Network attached adapters and ser2net: `serial.port: tcp://<host>:<port>` like zigbee2mqtt (all adapters,
  tested against the simulator only; `baudrate` / `rtscts` do not apply). TCP keepalive notices a dead connection
  within ~30 s. Like zigbee2mqtt, a lost adapter (serial or TCP) stops the program with an error, so run it under a
  supervisor that restarts it (systemd `Restart=on-failure`, Docker `restart: unless-stopped`).

## Network startup

zigbee2mqtt-rs starts the network the same way as zigbee2mqtt (zigbee-herdsman).

EmberZNet (zigbee-herdsman `ember` adapter):

1. The network on the dongle is compared with `configuration.yaml`: coordinator role, `pan_id`, `ext_pan_id` and
   `network_key` (exported from the dongle). If they match, the network is **resumed**; if the configured
   `channel` differs, the channel is changed over the air (Mgmt_NWK_Update_req).
2. On a mismatch the dongle **leaves** its network. Then, if `coordinator_backup.json` matches the configuration
   (PAN, extended PAN, channel, network key), the network is **restored** from it (network key frame counter and
   hashed TC link key included; paired devices keep working).
3. Otherwise a new network is **formed** from the configuration ("reset"): `database.db` is copied to
   `database.db.backup` and cleared, all devices have to be paired again.
4. `coordinator_backup.json` (open coordinator backup format, compatible with zigbee2mqtt) is written after a reset,
   when it is missing, once a day and on shutdown.

Z-Stack (zigbee-herdsman `zstack` adapter manager): the adapter state (`ZCD_NV_HAS_CONFIGURED_ZSTACK3`, NIB,
active network key) is compared with the configuration and `coordinator_backup.json`:

1. Configured and matching the configuration → **resumed** (the channel is changed over the air if it differs).
2. Not matching, but `coordinator_backup.json` matches the configuration → **restored**: a random provisioning
   network is commissioned, then the NIB (PAN, channel, extended PAN), network key, TC link key seed, frame counters
   (+2500) and coordinator IEEE address are written to NV and the adapter restarted.
3. Otherwise a new network is commissioned (BDB formation) from the configuration ("reset").
4. If the adapter matches the backup but not the configuration, startup stops with an error (like zigbee-herdsman),
   so a typo in `configuration.yaml` cannot wipe the network.

deCONZ (zigbee-herdsman `deconz` adapter): the stick's parameters (coordinator IEEE address as trust center, both
endpoint descriptors, network state, channel, `pan_id`, `ext_pan_id`, `network_key`) are compared with
`configuration.yaml`:

1. All matching → **resumed**.
2. Otherwise the network is taken offline, the configured parameters are written (a different channel is announced
   over the air first, Mgmt_NWK_Update_req) and the network brought up again; the firmware keeps them in its NV
   memory. If `coordinator_backup.json` matches the configuration, its coordinator IEEE address and network update
   ID are taken over, and, when the stick ran another network, its frame counter plus 1000 → **restored**.
3. Like zigbee-herdsman's deCONZ adapter, it never reports a new network ("reset"): `database.db` is kept.

**Warning:** like zigbee2mqtt, a wrong `pan_id` / `ext_pan_id` / `network_key` in `configuration.yaml` destroys
the existing network on the dongle.
