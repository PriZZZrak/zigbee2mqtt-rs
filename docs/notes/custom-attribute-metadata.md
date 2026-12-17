# Custom cluster attributes lack herdsman's `write` / `min` / `max`

Status: **mostly done** (2026-12-17). Found on 2026-12-09 by the bridge snapshot test
(migration step 8.4).

## Problem

herdsman-converters' `deviceAddCustomCluster` gives each attribute herdsman's metadata, e.g.
SONOFF SNZB-02P:

```js
temperatureCalibration: {name: "temperatureCalibration", ID: 0x2003, type: Zcl.DataType.INT16, write: true, min: -32768},
```

zigbee2mqtt publishes it in `bridge/definitions` (`custom_clusters`), where the frontend's Dev
console reads it.

## Done

* `CustomAttribute` (`crates/protocol/src/zcl/clusters.rs`) holds `write`, `report`, `scene`,
  `required`, `min`, `max`, `maxLen` and `default`; Rhai's `custom_cluster(..)` reads them, and
  native clusters are written as herdsman's literals (`CustomCluster::from_herdsman`).
* `rhaiport compare` / `cmp` compare each definition's `custom_clusters` with herdsman's
  (`device.customClusters` after the `start` event), and rhaiport emits the fields.
* The scripts' `custom_cluster(..)` maps have the fields; the native clusters of Tuya, Philips,
  OSRAM / LEDVANCE, Lumi, Develco and Legrand are herdsman's literals.

## To do

Native clusters still differing (`rp cmp` over every ported model, 2026-12-17): ORVIBO's
`manuSpecificOrvibo2` (12 models), `genLevelCtrl` (10), `lightingBallastCfg` (5), SONOFF's
`customClusterEwelink` (4), `hvacThermostat` (3), Schneider's light switch configuration (3), and
single models of `remoteKey`, Namron, Candeo, Ensystec, Heiman, Yandex and `closuresDoorLock`.
Rewrite each from herdsman's literal with `CustomCluster::from_herdsman`, then rerun `rp cmp`.

An attribute whose dictionary key differs from its `name` (MiCASAGasCounter's
`setSummationDelivered`, named `setCurrentSummationDelivered`) can't be expressed: the Rhai map's
key is the name.
