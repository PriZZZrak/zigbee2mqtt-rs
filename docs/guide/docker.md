---
description: "Run zigbee2mqtt-rs in Docker: a 28 MB scratch image with a static binary, the bundled device definitions and the zigbee2mqtt web UI."
---

# Docker

Statically linked (musl, static-pie) binary with the bundled device definitions in a `scratch` image (~28 MB:
binary, web UI, time zones).

## Published image

`docker.io/founek2/zigbee2mqtt-rs` is a multi-arch image (`linux/amd64` and `linux/arm64`, e.g. a
Raspberry Pi with a 64-bit OS): Docker pulls the right one.

```sh
docker run -d --name zigbee2mqtt-rs --restart unless-stopped \
  --device /dev/serial/by-id/usb-ITEAD_SONOFF_Zigbee_3.0_USB_Dongle_Plus_V2_xxxxxxxx-if00-port0 \
  -v ./data:/app/data -p 8080:8080 -e TZ=Europe/Prague \
  docker.io/founek2/zigbee2mqtt-rs:latest
```

With Docker Compose, replace `koenkk/zigbee2mqtt` in your zigbee2mqtt service with the same image:

```yaml
services:
  zigbee2mqtt:
    image: docker.io/founek2/zigbee2mqtt-rs:latest
    restart: unless-stopped
    devices:
      - /dev/serial/by-id/usb-ITEAD_SONOFF_Zigbee_3.0_USB_Dongle_Plus_V2_xxxxxxxx-if00-port0
    volumes:
      - ./data:/app/data
    ports:
      - 8080:8080
    environment:
      - TZ=Europe/Prague
```

## Building the image yourself

The web UI and settings schema are fetched during the build (`scripts/fetch-assets.sh`).

```sh
docker build -t zigbee2mqtt-rs .
# both architectures: docker buildx build --platform linux/amd64,linux/arm64 -t zigbee2mqtt-rs .
```

Then run it as above, with `zigbee2mqtt-rs` as the image.

## Notes

* `./data` must contain `configuration.yaml` (`serial.port` = the device path passed with `--device`); database,
  state, coordinator backup and the definition index are written there.
* The web UI is served from `/app/assets/frontend` without setting `frontend.package_dir`.
* Own definitions: put `*.rhai` files into `./data/external_converters` (the directory is optional). See [Support new devices](../device-support/support-new-devices.md).
  Check them without restarting: `docker exec zigbee2mqtt-rs /app/zigbee2mqtt-rs --validate`.
* The process runs as root (like the zigbee2mqtt image); with `--user` add `--group-add` for the serial device's
  group. `docker stop` (SIGTERM) shuts down cleanly (coordinator backup, state saved, `bridge/state` offline).
  A restart from the frontend (`bridge/request/restart`) shuts down the same way and starts the program again in
  the same process.
* Devices without a definition get one generated from their clusters (like zigbee2mqtt: shown as not supported, with
  `source: generated`). "Generate external definition" in the frontend returns that definition as a `*.rhai` script
  to save in `./data/external_converters` and adjust.
* Logs go to the console (`docker logs`) by default. With `advanced.log_output: [file]` they are written below
  `./data/log`. A container has no syslog daemon, so `syslog` output needs `advanced.log_syslog.host` set to the
  Docker host or a syslog server on the network (`localhost` is the container itself), or the host's socket mounted
  (`-v /dev/log:/dev/log` with `log_syslog: {protocol: unix, path: /dev/log}`). Docker's own
  [syslog logging driver](https://docs.docker.com/engine/logging/drivers/syslog/) is an alternative that needs no
  setting.
