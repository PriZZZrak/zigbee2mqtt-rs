# Archive

These documents record decisions, plans and evidence from earlier milestones.
Follow the [current documentation](../README.md) for operation and release
status. Dated evidence records live in [evidence/](../evidence/README.md).

## Completed plans and checklists

- [R1 database format parity plan](database-format-parity-plan.md) — see the [follow-up HIL report](../hil/2026-11-19-db-format-parity.md).
- [Initial converter runtime plan](converter-runtime-plan.md) — see the [implemented converter artifact design](../converter-artifact-generator.md).
- [0.1.1 release plan](release-plan-0.1.1.md) — released 2026-12-10; superseded by the [0.1.2 plan](../release-plan-0.1.2.md).
- [HIL plan](hil-plan.md) — executed 2026-11-27/28/29; see [HIL readiness](../hil-readiness.md).
- [HIL-2 checklist](hil-2-checklist.md) — executed 2026-11-29, verdict PASS.

## Paused automation

- [Observability workflow](observability-workflow.yml) — archived 2026-12-13, not
  executed. Telemetry, virtual-node and migration-rehearsal checks are run
  locally until post-release maintenance; the file restores to
  `.github/workflows/observability.yml`. Its path filter needs `hil_evidence/**`
  instead of the removed `hil_evidence.rs` before it is re-enabled.

## Converter design history

- [Converter engine feasibility study](converter-engine-study.md) — quickjs-oxide selected.
- [Converter artifact research](converter-artifact-research.md) — research baseline for the implemented artifact.
- [Converter runtime scheduler prototype](converter-runtime-scheduler-prototype.md) — prototype for the current scheduler.
- [Offline converter integration](converter-bridge-integration.md) — pre-production integration stage.
- [Async host validation](converter-async-host-validation.md) — non-blocking host prototype measurements.

## Cleanup inventory

- The old R1 root README and OpenWrt guide were replaced in place; Git
  retains their historical versions. The [production migration](../migration-production.md),
  [HIL runner](../hil-session-runner.md) and dated HIL records remain available.
- Experiment outputs, dated HIL records, golden corpora and differential
  fixtures serve as evidence or test inputs. The checked-in TLS keys are test
  fixtures; SDK/build output, production configuration and local backups are
  ignored.
- GitHub Pages retains the published IPKs and legacy converter mirror;
  new converter downloads target the pinned GitHub Release. The archived
  Boa branch and release tags remain available as historical evidence.
