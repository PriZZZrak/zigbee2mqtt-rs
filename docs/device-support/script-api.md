---
description: "Reference of the Rhai device script API of zigbee2mqtt-rs: definitions, converters, exposes and the helpers ported from zigbee-herdsman-converters."
---

# Device script API

Basic building block define natively in rust and exposed into Rhai script via functions. Additional tweaks and extensions can be define in Rhai. Every device will have Rhai script definition - follows similar design as zigbee-herdsman-converters.

Layout: one folder per brand, one file per device: `crates/devices/definitions/<brand>/<device>.rhai` (e.g. `crates/devices/definitions/sonoff/snzb_02ld.rhai`). Porting a definition from zigbee-herdsman-converters is described by the Claude Code skill in `.claude/skills/migrate-converter/`.

The full mapping of zigbee-herdsman-converters constructs to the Rhai API is
[`rhai-api.md`](../../.claude/skills/migrate-converter/references/rhai-api.md). To add a device
yourself, start with [Support new devices](support-new-devices.md).

## A definition

```rhai
device(#{
    zigbee_model: ["lumi.plug.maeu01"],          // and/or fingerprint: [#{ model_id, manufacturer_name, type, endpoints, priority }]
    white_label: [ #{ vendor, model, description, fingerprint: [...] } ],   // herdsman whiteLabel with fingerprint
    model: "SP-EUC01", vendor: "Aqara", description: "Smart plug EU",
    device_type: "Router",                        // forceDeviceType
    exposes: [ e::switch_(), e::power(), e::numeric("x", access::STATE).with_unit("W") ],
    extend:  [ battery(#{ voltage: true }), ias_zone_alarm(#{ zone_type: "contact", zone_attributes: ["alarm_1"] }) ],
    from_zigbee: [ fz::on_off(), #{ cluster: "genBasic", types: ["attributeReport"], convert: |msg, meta| #{ ... } } ],
    to_zigbee:   [ tz::on_off(), #{ key: ["x"], convert_set: |key, value, meta| #{ actions: [...], state: #{...} },
                                               convert_get: |key, meta| [ zcl::read("cluster", ["attr"]) ] } ],
    configure: [ zcl::bind("genOnOff"), zcl::report("genOnOff", "onOff", 0, 3600, 0) ],
    poll: #{ interval: 1800, option: "x_poll_interval", actions: [ zcl::read("genDeviceTempCfg", ["currentTemperature"]) ] },
});
```

## Notes

* Modern extends (native): `on_off`, `light`, `battery`, `ias_zone_alarm`, `temperature`, `humidity`, `identify`,
  `binary` / `numeric` / `enum_lookup` (any attribute, incl. custom clusters), `custom_cluster(name, id, #{..})`
  (`deviceAddCustomCluster`, names are per definition), `bind_cluster`, `force_power_source`, `quirk_checkin_interval`.
* Tuya: `tuya::base(#{ time_start, force_time_updates })`, `tuya::light(#{..})`, `tuya::electricity_measurement_poll()`,
  datapoints `tuya::dp_value(dp)` / `tuya::send_dp(dp, tuya::DP_VALUE, v)`.
* SONOFF: `sonoff::ewelink_cluster()`, `sonoff::external_switch_trigger_mode()`, `sonoff::inching_control_set()`,
  `sonoff::external_switch_actions(#{ min_version, model_id })` (exposes depend on the device's firmware).
* `zcl::save_attributes(cluster, #{..})` = herdsman `saveClusterAttributeKeyValue`, `zcl::set_power_source(..)`.
* Device lookup follows herdsman `findByDevice`: candidates by modelID, fingerprint (priority) before zigbee model, then a
  white label with a matching fingerprint changes model / vendor / description (e.g. an eWeLink branded SNZB-04 is
  `SNZB-04_eWeLink`, like in zigbee2mqtt).
* `/set` follows zigbee2mqtt: the whole message is `meta.message`, `state` / `brightness` first (last for OFF), a
  converter handling several keys runs once, the optimistic state is published once.
* Definitions are loaded lazily: at startup only an index (model IDs, fingerprints, white labels) is built and cached in
  `<data>/device_definitions_index.json` (per script, refreshed when its size / mtime changes). A script is compiled
  when a paired or joining device needs it, and only its functions are kept (needed by Rhai converters). White labels
  share the body of their definition. Measured: 550 definitions cost ~1 MB (was ~28 MB when all were compiled), indexing
  takes ~70 ms without and ~5 ms with the cache. A changed script needs a restart, except an external one saved
  through the frontend's converter editor or `bridge/request/converter/save` (indexed again right away).
* Script converters are pure: `from_zigbee` returns a state map, `to_zigbee` returns actions
  (`zcl::read/write/command/bind/report`), Rust executes them.
* Rhai keywords get a trailing underscore: `e::switch_()`, `e::enum_()`.
* Script functions cannot see top-level `const`s at call time; use module constants such as `lumi::MANUFACTURER_CODE`.
* Exposes, options (calibration / precision / converter options) and precision rounding follow
  herdsman-converters' `prepareDefinition` / `postProcessConvertedFromZigbeeMessage`.
