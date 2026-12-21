---
description: "Run zigbee2mqtt-rs in Docker: a 28 MB image for amd64, arm64, armv7 and armv6 with the bundled device definitions and the zigbee2mqtt web UI."
---

# Docker

`docker.io/founek2/zigbee2mqtt-rs` is a ~28 MB image for `linux/amd64`, `linux/arm64` (e.g. a Raspberry Pi with
a 64-bit OS), `linux/arm/v7` (a 32-bit OS on a Raspberry Pi 2 or newer) and `linux/arm/v6` (a Raspberry Pi Zero,
Zero W or 1). It contains the program, its device definitions and the web UI.

## Docker Compose

Put your `configuration.yaml` into `./data` (see [Configuration](configuration.md)), then:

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

```sh
docker compose up -d
```

The web UI is at port 8080. Coming from zigbee2mqtt, only the `image:` line changes.

## docker run

```sh
docker run -d --name zigbee2mqtt-rs --restart unless-stopped \
  --device /dev/serial/by-id/usb-ITEAD_SONOFF_Zigbee_3.0_USB_Dongle_Plus_V2_xxxxxxxx-if00-port0 \
  -v ./data:/app/data -p 8080:8080 -e TZ=Europe/Prague \
  docker.io/founek2/zigbee2mqtt-rs:latest
```

## Good to know

- **`TZ`** sets the local time (UTC without it): `last_seen: ISO_8601_local`, log directory names, the time sent to
  devices that ask for it.
- **Logs**: `docker logs zigbee2mqtt-rs`. For log files in `./data/log`, set `advanced.log_output: [console, file]`.
  For syslog, see [`advanced.log_syslog`](../reference/settings.md#advanced-log_syslog): `localhost` is the
  container itself, so point it to the Docker host or another server.
- **Your own device definitions** go into `./data/external_converters`
  ([Support new devices](../device-support/support-new-devices.md)). Check them without a restart:
  `docker exec zigbee2mqtt-rs /app/zigbee2mqtt-rs validate`.
- **`docker stop`** shuts down cleanly: the state and the coordinator backup are saved.
- The program runs as root, like zigbee2mqtt's image. With `--user`, also give it the serial device's group
  (`--group-add dialout`).

## Building the image yourself

```sh
docker build -t zigbee2mqtt-rs .
# several architectures: docker buildx build --platform linux/amd64,linux/arm64,linux/arm/v7,linux/arm/v6 -t zigbee2mqtt-rs .
```

The web UI is downloaded during the build. Then use `zigbee2mqtt-rs` as the image above.
