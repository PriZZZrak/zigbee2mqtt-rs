# Hardware-in-the-loop evidence

Dated records from Routerich AX3000 / Dongle-P sessions. Each report reflects
the binary, package, upstream pins and date in its own header; it is not a
description of current behaviour. Current status and pins are in the
[documentation index](../README.md), [HIL readiness](../hil-readiness.md) and
the [0.1.2 release plan](../release-plan-0.1.2.md).

The destructive 2026-11-10 restore/commissioning runs formed a new network and
must not be repeated on the live installation. The 2026-11-29 HIL-2 rollback and
the 2026-12-02 production cutover superseded them.

## Adapter and early transport

- [Adapter dump, 2026-11-09](2026-11-09-adapter-dump.md)
- [Dongle Plus in the container, 2026-11-09](2026-11-09-dongle-plus.md)
- [Real-data re-check, 2026-11-09](2026-11-09-real-data-validation.md)
- [Upstream z2m oracle run, 2026-11-09](2026-11-09-z2m-run.md)
- [AdapterBackup, 2026-11-10](2026-11-10-adapter-backup.md)
- [Manager start, 2026-11-10](2026-11-10-manager-start.md)
- [ZStackAdapter start/stop, 2026-11-10](2026-11-10-zstack-adapter-start.md)
- [ZStackAdapter remaining surfaces, 2026-11-10](2026-11-10-zstack-remaining.md)
- [ZStackAdapter event/ZCL slice, 2026-11-10](2026-11-10-zstack-zcl.md)

## Destructive restore/commissioning (historical, do not repeat)

- [Manager restore/commissioning, 2026-11-10](2026-11-10-manager-restore.md)
- [NV recovery attempt, 2026-11-10](2026-11-10-nv-recovery-attempt.md)
- [Upstream z2m oracle after restore, 2026-11-10](2026-11-10-z2m-oracle-after-restore.md)

## Rust port and R1 acceptance

- [Rust port startup, 2026-11-16](2026-11-16-rust-port-startup.md)
- [Crash / kill -9 / respawn recovery, 2026-11-17](2026-11-17-crash-recovery.md)
- [Packaged service install + reboot, 2026-11-17](2026-11-17-packaged-service.md)
- [CP-12 acceptance repeat, 2026-11-18](2026-11-18-cp12-repeat.md)
- [Final R1 acceptance, 2026-11-18](2026-11-18-final-r1-acceptance.md)
- [Database/config format parity, 2026-11-19](2026-11-19-db-format-parity.md)
- [Diagnostics overhead, 2026-11-30](2026-11-30-diagnostics-overhead.md)
