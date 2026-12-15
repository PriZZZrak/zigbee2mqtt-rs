---
description: "Which zigbee2mqtt configuration.yaml settings zigbee2mqtt-rs supports, how they are read, and the environment variable overrides."
---

# Configuration

zigbee2mqtt-rs reads zigbee2mqtt's `configuration.yaml` and supports a subset of its settings.

## How settings are read

- configuration.yaml - supports subset of the features
- `ZIGBEE2MQTT_CONFIG_*` environment variables override settings with zigbee2mqtt's names
  (`ZIGBEE2MQTT_CONFIG_SERIAL_PORT`, `ZIGBEE2MQTT_CONFIG_MQTT_BASE_TOPIC`, ...). Unlike zigbee2mqtt they are never
  written to configuration.yaml (removing a variable brings back the file's value), an invalid number is an error
  instead of `NaN`, and only settings zigbee2mqtt-rs uses can be set (others are logged and ignored). A setting a
  variable sets can't be changed through `bridge/request/options` (the frontend gets an error naming the variable)
- database.db - supports subset of the features
- Settings in effect are reported in `bridge/info` (env overrides included); settings that are not implemented are
  reported with the value zigbee2mqtt-rs actually uses (e.g. `advanced.log_console_json: false`)
- Changed settings (`bridge/request/options`, `device/options`, `group/options`) take effect right away unless
  zigbee2mqtt's settings schema marks them `requiresRestart` (a flag on an object covers its fields: all of
  `availability`, `mqtt`, `serial`, `homeassistant`, `health.interval`, ...). Then `restart_required` is set until the
  next start. Unlike zigbee2mqtt, a flagged setting asks for a restart only when its value changed: the web UI sends a
  whole settings tab, and zigbee2mqtt asks for a restart on every save of the Advanced tab. Settings of zigbee2mqtt-rs
  only (`mqtt.enabled`, `advanced.cache_state_save_interval`, ...) declare their own flag
- `passlist` / `blocklist` also apply to Green Power devices. zigbee-herdsman creates a Green Power device on its
  commissioning frame without asking zigbee2mqtt's join filter, so zigbee2mqtt lets a blocked or unlisted Green Power
  device join; zigbee2mqtt-rs ignores its commissioning (no pairing is sent, no device is created)

## Supported settings

* Availability follows zigbee2mqtt's extension: settings (`availability: true` or the object, per device
  `availability: false | {timeout, ...}`), ping (genBasic `zclVersion` read) queue with retry, jitter and backoff /
  pause, offline timer for battery devices, state read after a reconnect / announce, rename moves the retained topic.
  Published retained with QoS 1 like zigbee2mqtt. Groups are online while one of their members is (when
  availability is enabled for all members). Changed settings apply to the next check (zigbee2mqtt reads them the same
  way, yet asks for a restart).
* MQTT: `mqtt://` and `mqtts://` (TLS with rustls: `ca`, `cert` / `key`, `reject_unauthorized`, `server_name`),
  `keepalive`, `include_device_information`, `force_disable_retain`, per device / group `retain` and `qos` (0, 1 or
  2) of state messages. MQTT 3.1.1 (`version: 4`, the default) and
  MQTT 5 (`version: 5`: `maximum_packet_size`, per device / group `retention` as the message expiry of state
  messages, the broker's disconnect reason logged). MQTT 3.1 (`version: 3`) is not supported (rumqttc has no 3.1).
  `server_name` changes the name the certificate is verified against, not the SNI (always the host).
* `advanced`: `cache_state`, `cache_state_persistent`, `cache_state_send_on_startup`, `elapsed`, `output` (`json`,
  `attribute`, `attribute_and_json`), `transmit_power`, `adapter_concurrent` (requests running at once, as in
  herdsman: a request keeps its place until its response, and requests to one device run one at a time, in order;
  without it herdsman's defaults: 16, 2 on Z-Stack older than 3.x.0) are supported. `adapter_delay` is not (herdsman's EmberZNet and Z-Stack adapters
  ignore it). Logging: see below. `serial.disable_led` is not supported. `enable_external_js` (default `true`) turns
  the external definitions and the frontend's converter editor on or off.
* Logging (`advanced`), as zigbee2mqtt:
  * `log_level` (changes apply right away), `log_debug_to_mqtt_frontend`; `RUST_LOG` (e.g.
    `RUST_LOG=zigbee2mqtt_rs=debug`) overrides `log_level` for every output.
  * `log_output`: any of `console`, `file`, `syslog`. **The default is `[console]`**, unlike zigbee2mqtt's
    `[console, file]`: no log files unless you ask for them, which spares an SD card. Add `file` for zigbee2mqtt's
    behaviour.
  * `file`: `log_directory` (default `<data>/log/%TIMESTAMP%`, a directory per start named by the local start time,
    `2026-12-15.09-30-05`), `log_file` (default `log.log`, may contain `%TIMESTAMP%`), `log_rotation` (default
    `true`: at 10 MB `log.log` becomes `log1.log`, `log1.log` becomes `log2.log`, three files are kept),
    `log_symlink_current` (a `current` link to this start's directory), `log_directories_to_keep` (default 10: older
    log directories are removed at start, only when `log_directory` contains `%TIMESTAMP%`). The lines have the
    console's format (without colours), not zigbee2mqtt's `[timestamp] level: namespace: message`.
  * `syslog`: `log_syslog` with winston-syslog's options: `host` (default `localhost`), `port` (514), `protocol`
    (`udp4` (default), `udp6`, `tcp4`, `tcp6`, `unix` / `unix-connect` with `path`), `type` (`BSD`, the default, or
    `5424`), `app_name` (`Zigbee2MQTT`), `localhost` (the host named in the message), `pid`, `facility` (`local0`),
    `eol`. Messages are zigbee2mqtt's (`<namespace>: <message>`). Not supported: `tls*` (a warning is logged and
    syslog stays off). Unlike winston-syslog, messages that can't be sent (no TCP connection) are dropped, not
    queued, and RFC 5424 timestamps are UTC (`...Z`).
  * Not supported: `log_console_json`, `log_namespaced_levels`, `log_debug_namespace_ignore`, `timestamp_format`
    (reported only).
