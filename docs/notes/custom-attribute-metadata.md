# Custom cluster attributes lack herdsman's `write` / `min` / `max`

Status: **done** (2026-12-17), but for the differences below. Found on 2026-12-09 by the bridge snapshot test
(migration step 8.4).

## Problem

herdsman-converters' `deviceAddCustomCluster` gives each attribute herdsman's metadata, e.g.
SONOFF SNZB-02P:

```js
temperatureCalibration: {name: "temperatureCalibration", ID: 0x2003, type: Zcl.DataType.INT16, write: true, min: -32768},
```

zigbee2mqtt publishes it in `bridge/definitions` (`custom_clusters`), where the frontend's Dev
console reads it, and zigbee-herdsman checks a write of the attribute by name against it
(`processAttributeWrite`).

## Done

* `CustomAttribute` (`crates/protocol/src/zcl/clusters/custom.rs`) holds `write`, `report`, `scene`,
  `required`, `min`, `max`, `maxLen` and `default`; Rhai's `custom_cluster(..)` reads them, and
  native clusters are written as herdsman's literals (`CustomCluster::from_herdsman`).
* Writes and reads of an attribute given by name are checked as herdsman's `Endpoint.write` /
  `read` check them (`AttributeRules` in `crates/protocol/src/zcl/restrictions.rs`, called by
  `resolve_records` / `resolve_read` in `crates/zigbee/src/execute/zcl/resolve.rs`), with the
  custom attributes over herdsman's table. An attribute given by number is written as it is.
* `rhaiport compare` / `cmp` compare each definition's `custom_clusters` with herdsman's
  (`device.customClusters` after the `start` event), and rhaiport emits the fields.
* The scripts' `custom_cluster(..)` maps have the fields (also ORVIBO's base module and the
  Slacky DIY `genLevelCtrl`); the native clusters of Tuya, Philips, OSRAM / LEDVANCE, Lumi,
  Develco and Legrand are herdsman's literals.

## What still differs

`rp cmp` over every ported model (2026-12-17) reports these custom cluster differences:

* An attribute or cluster whose dictionary key differs from its `name` can't be expressed: the
  key is the name here. herdsman finds it by the key and names decoded messages after `name`.
  MiCASAGasCounter's `seMetering` attribute `setSummationDelivered` is named
  `setCurrentSummationDelivered`. ZB-ZL01's cluster `closuresDoorLock` is named
  `customClusterDoorLock`, so herdsman's messages of the cluster carry that name and its
  `closuresDoorLock` converters don't match them. Neptun.Smart's attribute `addMode` is named
  `AddMode`.
* HS2AQ-EM's `heimanSpecificAirQuality` leaves out herdsman's commands `setLanguage` (0x011b),
  `setUnitOfTemperature` (0x011c) and `getTime` (0x011d): a ZCL command ID is one byte, so they
  can't be sent (`crates/devices/definitions/heiman/base/air_quality.rhai`).
* WHD02 matches another definition (the Aubess white label of TS000F_power), not a cluster
  problem.
