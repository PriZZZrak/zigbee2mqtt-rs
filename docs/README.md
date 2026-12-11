# Documentation

Current pins (2026-12-11): zigbee2mqtt **2.14.4** (`11eb3b11`), herdsman
**11.3.0**, converters **26.139.0**, Windfront **2.15.5**. The target product
release is **0.1.2**; `0.1.2-rc1` is the telemetry-enabled validation build and
the final package will be telemetry-free.

Documents without a historical banner describe current behaviour. Dated HIL
reports, parity checklists and benchmarks live under [evidence/](evidence/README.md)
and are evidence at the pin and date in their header; they are not current
operational guidance.

## Using the bridge

- [Current status, parity estimates and limitations](STATUS.md)
- [OpenWrt packages, signed feed and service setup](openwrt-packaging.md)
- [Building an OpenWrt package with the SDK](../packaging/openwrt-pkg/README.md)
- [Production migration and rollback plan](migration-production.md) — executed 2026-12-02
- [Remote diagnostics](observability.md) (release-candidate builds only) and [Virtual Node Oracle](../tools/virtual-node/README.md)
- [0.1.2 release plan](release-plan-0.1.2.md) and [release notes](releases/v0.1.2.md)

## Current development and operations

- [Porting and parity rules](porting-parity.md), [parity matrix](parity-matrix.md) and [dependency map](dependency-map.md)
- [Converter artifacts, manifest and resolver](converter-artifact-generator.md)
- [Converter host API coverage](host-api-coverage.md) and [coverage plan](converter-coverage-plan.md)
- [External JS port plan](external-js-port-plan.md)
- [OTA port plan](ota-port-plan.md)
- [Oracle tooling](../tools/oracle/README.md) and [golden corpus](../tools/bench/README.md)
- [HIL readiness and results](hil-readiness.md), [HIL session runner](hil-session-runner.md) and [dated HIL reports](hil/README.md)
- [Routerich diagnostics overhead (offline mock traffic)](hil/2026-11-30-diagnostics-overhead.md)
- [Provenance and third-party notices](../THIRD_PARTY_NOTICES.md)

## Evidence records

All evidence documents live in [evidence/](evidence/README.md). They are frozen
at their recorded pin or measurement date; use them as evidence, not as a
description of the current tree.

- Parity checklists: [adapter](evidence/adapter-test-parity.md), [controller](evidence/controller-test-parity.md), [device](evidence/device-test-parity.md), [ZCL](evidence/zcl-test-parity.md), [ZNP](evidence/znp-test-parity.md), [Z-Stack adapter](evidence/zstack-adapter-test-parity.md), [onboarding](evidence/onboarding-test-parity.md), [z2m controller](evidence/z2m-controller-test-parity.md), [extensions](evidence/extension-test-parity.md)
- Benchmarks and measurements: [Node converter baseline](evidence/converter-benchmark-baseline.md), [memory characterization](evidence/mem-001.md), [ZCL catalog cost](evidence/zcl-catalog-performance.md)
- [Test coverage audit](evidence/test-coverage-audit.md), [coverage measurement](evidence/coverage.md), [fuzz corpus](evidence/fuzz.md), [wire differential](evidence/wire-differential.md) and [MQTT broker differential](evidence/mqtt-broker-differential.md)
- [Home Assistant audit](evidence/homeassistant-audit.md) and [HA trigger picker investigation](evidence/ha-trigger-picker.md)

## Historical material

Archived plans, studies and the completed 0.1.1 release plan live in
[archive/](archive/README.md); dated HIL records remain in [hil/](hil/README.md).
The previous Boa implementation and its parity material are on the
[archive branch](https://github.com/PriZZZrak/zigbee2mqtt-rs/tree/archive/boa-js-host-20261106).
