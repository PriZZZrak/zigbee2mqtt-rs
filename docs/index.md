---
layout: home

hero:
  name: zigbee2mqtt-rs
  text: zigbee2mqtt in Rust
  tagline: The same MQTT and WebSocket API as zigbee2mqtt, in a single binary using a few MB of memory.
  image:
    src: /logo.webp
    alt: zigbee2mqtt-rs logo, a crab dressed as a bee
  actions:
    - theme: brand
      text: Get started
      link: /guide/getting-started
    - theme: alt
      text: Supported devices
      link: /devices/
    - theme: alt
      text: GitHub
      link: https://github.com/founek2/zigbee2mqtt-rs

features:
  - title: Drop-in replacement
    details: Same MQTT topics, payloads and WebSocket API, so the zigbee2mqtt web UI and Home Assistant work unchanged. Your configuration.yaml and database.db are used as they are.
    link: /reference/compatibility
  - title: Small footprint
    details: About 5 MB of memory instead of 130 MB. Runs next to Home Assistant on small hosts such as a Raspberry Pi Zero.
  - title: 4250 device definitions
    details: Ported 1:1 from zigbee-herdsman-converters to Rhai scripts, compiled only for the devices you pair.
    link: /devices/
  - title: Your own devices
    details: Write a definition in Rhai, edit it in the web UI's Dev console and use it without a restart.
    link: /device-support/support-new-devices
---

## Why

zigbee2mqtt-rs is zigbee2mqtt written in Rust. It uses the same WebSocket API and MQTT as the
JavaScript version, the API that Home Assistant's integration uses, so it can replace zigbee2mqtt.
This makes it possible to run everything on a single computer with 512 MB of RAM.

The main concern when porting zigbee2mqtt to Rust is losing the power of dynamic device
converters. zigbee2mqtt-rs uses the Rhai scripting language for them: the definitions are ported
1:1 from [zigbee-herdsman-converters](https://github.com/Koenkk/zigbee-herdsman-converters), and
only the scripts of paired devices are compiled at startup, mostly into native Rust.

| Measurement  | zigbee2mqtt | zigbee2mqtt-rs | Improvement  |
| ------------ | ----------- | -------------- | ------------ |
| Memory usage | 130 MB      | 5 MB           | 26x less     |
| Files        | 7 361       | 1              | 7 361x fewer |
| Size         | 146 MB      | 28 MB          | 5x smaller   |

Size is the size of the Docker image (`linux/amd64`, unpacked): `koenkk/zigbee2mqtt` 2.14.4 and
`founek2/zigbee2mqtt-rs`.
