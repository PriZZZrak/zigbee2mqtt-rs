---
description: "Home Assistant MQTT discovery in zigbee2mqtt-rs: the same entities, unique IDs and discovery topics as zigbee2mqtt."
---

# Home Assistant

`homeassistant: true` (or an object with `discovery_topic`, `status_topic`, `legacy_action_sensor`,
`experimental_event_entities`) enables MQTT discovery like zigbee2mqtt's `homeassistant` extension:

* Every interviewed device with a definition gets retained configs under
  `homeassistant/<component>/<ieee>/<object_id>/config`, built from its exposes with zigbee2mqtt's mapping and lookup
  tables (lights, switches, sensors, binary sensors, numbers, selects, buttons, texts, climate, covers, locks, fans,
  sirens, events, scenes), plus `last_seen` (when enabled) and a firmware `update` entity for OTA capable devices. Entity
  ids, unique ids, availability and device info are the same as zigbee2mqtt's, so switching an existing Home
  Assistant installation keeps its entities.
* The bridge gets its entities (connection state, permit join, version, ...).
* Groups with members get configs under `homeassistant/<component>/<encoded base topic>_<group id>/<object_id>/config`
  like zigbee2mqtt: one light / switch / lock / cover entity per kind of member expose (color modes and color
  temperature range all members support), with `group` listing the members' entities so Home Assistant groups them.
  Membership changes rediscover the group; renaming and removing it work like for devices.
* `action`s become MQTT device triggers (published when a value is first seen) and are republished on
  `<friendly_name>/action`; `experimental_event_entities` adds an `event` entity, `legacy_action_sensor` the old
  sensor (reset to `""` after each action).
* At startup the retained configs are read back for 5 s: unchanged ones are not published again, those of removed
  entities are cleared. Removing a device clears its configs; a rename with "update Home Assistant entity ID"
  (`homeassistant_rename`) clears them first.
* When Home Assistant publishes `online` on `homeassistant/status`, the cached states are republished after 30 s.
* Per device in `devices.<ieee>`: `homeassistant: false` excludes the device, `homeassistant: {name: ..., <object_id>:
  null | {type, object_id, ...}}` overrides like in zigbee2mqtt. `frontend.url` sets the `configuration_url` links.
* Only a hash of each published config is kept in memory.
