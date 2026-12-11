# Documentation

## Using the bridge

- [OpenWrt packages, signed feed and service setup](openwrt-packaging.md)
- [Building an OpenWrt package with the SDK](../packaging/openwrt-pkg/README.md)
- [Production migration and rollback plan](migration-production.md) — executed 2026-12-02
- [Remote diagnostics](observability.md) and [Virtual Node Oracle](../tools/virtual-node/README.md)

## Development and evidence

- [Porting and parity rules](porting-parity.md), [parity matrix](parity-matrix.md) and [dependency map](dependency-map.md)
- [Converter artifacts, manifest and resolver](converter-artifact-generator.md) and [bridge integration](converter-bridge-integration.md)
- [External JS port plan](external-js-port-plan.md)
- [OTA port plan](ota-port-plan.md)
- [Oracle tooling](../tools/oracle/README.md), [golden corpus](../tools/bench/README.md) and [coverage](coverage.md)
- [R1 acceptance](hil/2026-11-18-final-r1-acceptance.md), [converter HIL evidence](hil-readiness.md) and [HIL runner](hil-session-runner.md)
- [Routerich diagnostics overhead (offline mock traffic)](hil/2026-11-30-diagnostics-overhead.md)
- [0.1.2 release plan](release-plan-0.1.2.md) and [release notes](releases/v0.1.2.md)
- [Provenance and third-party notices](../THIRD_PARTY_NOTICES.md)

## Historical material

- [Archived plans](archive/README.md); dated HIL records remain in [hil/](hil/).
- [Converter engine study](converter-engine-study.md), [scheduler prototype](converter-runtime-scheduler-prototype.md) and [artifact research](converter-artifact-research.md) record design decisions and measured results. For current behavior, use the artifact and packaging guides above.
- The previous Boa implementation and its parity material are on the [archive branch](https://github.com/PriZZZrak/zigbee2mqtt-rs/tree/archive/boa-js-host-20261106).
