---
description: "Configure zigbee2mqtt-rs with zigbee2mqtt's configuration.yaml: an example configuration and where to find every setting."
---

# Configuration

zigbee2mqtt-rs reads `configuration.yaml` from its data directory (`data`, `--data DIR`, `/app/data` in Docker),
in the same format as zigbee2mqtt. An existing zigbee2mqtt data directory works as it is: make a backup first.

## Example

A start: set `serial.port` to your coordinator and `mqtt.server` to your broker.

<<< @/../examples/configuration.yaml

Every setting, with its default and what it does: [Settings reference](../reference/settings.md).

## Good to know

- **Changes** made in the web UI (or with `bridge/request/options`) apply right away, except those marked *Restart
  required* in the reference: the web UI then asks for a restart.
- **Environment variables** override settings: `ZIGBEE2MQTT_CONFIG_` and the setting's path in capitals
  (`ZIGBEE2MQTT_CONFIG_SERIAL_PORT`, `ZIGBEE2MQTT_CONFIG_MQTT_SERVER`); the reference names each. They are never
  written to `configuration.yaml`, and a setting a variable sets can't be changed in the web UI.
- **Secrets** can live in `secret.yaml` next to `configuration.yaml`: `password: '!secret password'`.
- **Defaults that differ from zigbee2mqtt**: logs go to the console only (add `file` to `advanced.log_output` for log
  files), and devices asking for a firmware update don't trigger an update check (`ota.disable_automatic_update_check`).
  Other differences: [Compatibility](../reference/compatibility.md#configuration).
