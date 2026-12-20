---
description: "The 4551 Zigbee device definitions of zigbee2mqtt-rs, ported from zigbee-herdsman-converters: search by vendor, model or description."
title: Supported devices
---

# Supported devices

Devices whose zigbee-herdsman-converters definition is ported to a Rhai script in
[`crates/devices/definitions/`](../../crates/devices/definitions/). Each device has a page with
how it is recognized, its exposes and options. A few devices that zigbee2mqtt doesn't have are
marked *Not in zigbee2mqtt*; their page says where the definition comes from.

- **State:** ✅ fully ported (same exposes, options and converters as zigbee-herdsman-converters
  26.139.0), 🟡 partially ported (the device's page says what is left out).
- **Verified:** tested on real hardware. `paired` means joined and interviewed, control and
  reporting not yet confirmed. `no` means tested only in `cargo test` (exposes compared with
  zigbee2mqtt, converter tests).
- **Ported:** when the port was added.

Your device isn't here? [Support new devices](../device-support/support-new-devices.md) shows how
to add it yourself.

<script setup>
import DeviceList from './DeviceList.vue'
</script>

<DeviceList />

## Not ported yet

The remaining Shelly definition of zigbee-herdsman-converters 26.139.0 needs building blocks that
scripts don't have yet:

| Device | Missing |
| --- | --- |
| Shelly SBTR-001AEU (BLU TRV) | attribute reports sent by the coordinator, external temperature / occupancy requests confirmed with retries |

The remaining Xiaomi / Aqara definitions (`src/devices/lumi.ts`):

| Device | Missing |
| --- | --- |
| Curtain motors and blinds: ZNCLDJ11LM, ZNCLDJ12LM, ZNCLDJ14LM, ZNCLDJ01LM, ZNGZDJ11LM, ZNGZDJ16LM, ZNCLBL01LM, ZNJLBL01LM, ZNMHLDJ01LM, C200 | `lumi_curtain_*` converters and the `lumiCurtain*` extends (position, calibration, traverse time, motor state), cover state strings in the Lumi attribute decoder |
| DS-K02D/DS-K02E (Shutter switch H2 EU) | the curtain support above, `lumiAqaraH2EuShutterSwitchAction`, its configure and multi-endpoint skip list |
| RTCZCGQ11LM (FP1), FP1E, PS-S04D, FP310 | presence regions (FP1), the `fp1e*` / presence radar extends (target distance, spatial learning, AI interference, restart) |
| SRTS-A01 (TRV E1) | `lumi_trv` (schedule, valve detection, away preset, external sensor), climate exposes |
| TH-S04D (W100), WT-A03E (W600), UT-A01E (W500) | external sensor linkage, `w600*` thermostat / schedule / heartbeat extends |
| ZNYB01LM (Bathroom heater T1) | `lumiBathroomHeaterT1` (fan / heater modes over Lumi structs) |
| ZNCWWSQ01LM (Pet feeder) | `lumi_feeder` (feeding schedule and portions over the Lumi TLV command) |
| CTP-R01 (Cube T1 Pro) | `lumi_cube_operation_mode` and the cube action decoding of `0x00F7` |
| ACN002 (Smart Toilet T1) | `lumi_toilet` (lid, seat, night light, seat / water temperature settings) |

All Nous definitions (own definitions and white labels with a fingerprint) are ported. Nous E14 and C1 are white labels without a fingerprint: zigbee2mqtt shows those devices as Tuya
TS0601_vibration_alarm_sensor and TS0044.
