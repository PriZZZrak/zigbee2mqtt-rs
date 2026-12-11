# HA device trigger picker investigation

> **Historical / superseded.** Investigation result; it documents an upstream/frontend limitation and does not describe current required work.

Status: **investigated; HA frontend limitation confirmed for the published
payload. No bridge contract change.** `homeassistant.legacy_action_sensor: true`
remains the supported operational path.

## Symptom

`homeassistant/device_automation/<ieee>/action_<value>/config` is published and
retained, appears in HA's MQTT debug information, but the trigger does not
appear in the HA 2026.11 automation device picker. The Moes `ZT-B-EU1`
(`0x60a423fffe6eca31`) and the Tuya `ZT-B-EU3` expose `action` values and are
the reproduction devices.

## Method

1. Captured the live retained topics from the broker:
   `mosquitto_sub -t 'homeassistant/device_automation/0x60a423fffe6eca31/#' -v`.
2. Ran the pinned upstream HomeAssistant extension oracle for the same device:
   `tsx --tsconfig .upstream/zigbee2mqtt/tsconfig.json \
   tools/virtual-node/ha-action-oracle.mjs --out /tmp/ha-upstream.json`
   (`tools/virtual-node/fixtures/ha-action-zt-beu1.json`).
3. Compared field-by-field, ignoring only `device.sw_version`,
   `device.hw_version` and `origin.sw` (fixture defaults vs the live build).

Evidence: `backups/20261206-ha-action/` (`live-retained.txt`,
`upstream-oracle.json`).

## Result

- The live `action_single` and `action_double` payloads are an exact match for
  the pinned upstream output: `automation_type=trigger`, `type=action`,
  `subtype/payload=<value>`, topic `zigbee2mqtt/<name>/action`, device and
  origin blocks.
- `action_hold` is not retained on the live broker because the bridge, like
  upstream `publishDeviceTriggerDiscover`, creates a trigger on the first
  observed action publish, not during initial discovery. The oracle drives all
  three actions, so it produces three payloads. This is parity behaviour, not
  a Rust defect.
- The payloads are valid MQTT device triggers (the same shape is accepted by
  HA's MQTT integration). Therefore the missing automation-picker entry is an
  HA 2026.11 frontend/device-trigger filtering issue, not a bridge payload
  difference.

## Decision

- Do not change the published device-trigger contract without HA evidence:
  upstream emits the same payload.
- Keep `legacy_action_sensor: true` as the working operational path for action
  automations; the device triggers remain published for clients that consume
  the raw MQTT trigger.
- Revisit only if a newer HA release or the upstream project changes the
  trigger schema; capture a fresh oracle/live diff first.
