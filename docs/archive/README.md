# Archived plans

These documents record decisions and evidence from earlier milestones. Follow
the [current documentation](../README.md) for operation and release status.

- [R1 database format parity plan](database-format-parity-plan.md) — see the [follow-up HIL report](../hil/2026-11-19-db-format-parity.md).
- [Initial converter runtime plan](converter-runtime-plan.md) — see the [implemented converter artifact design](../converter-artifact-generator.md).

## Cleanup inventory

- The old R1 root README and OpenWrt guide were replaced in place; Git
  retains their historical versions. The [HIL plan](../hil-plan.md), migration
  procedure and runner examples remain for approved sessions or rehearsals.
- Experiment outputs, dated HIL records, golden corpora and differential
  fixtures serve as evidence or test inputs and stay in their existing paths.
  The checked-in TLS keys are test fixtures; SDK/build output, production
  configuration and local backups are ignored. No tracked build output,
  production configuration or private signing key was found on `main` in
  the cleanup scan.
- GitHub Pages retains the published IPKs and legacy converter mirror;
  new converter downloads target the pinned GitHub Release. The archived
  Boa branch and release tags remain available as historical evidence.
