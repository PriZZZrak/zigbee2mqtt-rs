# Routerich diagnostics overhead (offline mock traffic)

Date: 2026-11-30
Host: Routerich AX3000 v1, RouteRich/OpenWrt 24.10.8, aarch64
Kernel: `6.6.144 #0 SMP`
Binary: `/tmp/diagnostics_bench`
SHA-256: `88630dd3315cf0dbe608198020cd1ad6e5f1c872f594df816c75e924579e46c4`
Size: 2,960,848 B (static aarch64-musl)
Workload: `diagnostics_bench --devices 3`, 7 events/iteration
(`frame`, `decoded`, `publish`, `mqtt_in`, `mqtt_out`, `host_request`,
`converter_call`) through the real recorder. No serial port, coordinator,
MQTT broker, Home Assistant or log server was used. The live Node.js service
was not stopped or reconfigured; PID 6570 stayed alive throughout.

Diagnostics files were written to `/tmp` (tmpfs), not overlay.

## Results

| Mode | Iterations | Events | Elapsed | CPU total | µs/event | RSS peak | VmSize | Final file set |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| off | 100,000 | 700,000 | 2.699 s | 2.06 s | 3.86 | 1.1 MB | 3.6 MB | 0 |
| operational | 100,000 | 700,000 | 19.440 s | 15.92 s | 27.77 | 2.8 MB | 7.4 MB | 16.0 MB (4 MiB × 4) |
| extended | 50,000 | 350,000 | 13.353 s | 11.25 s | 38.15 | 3.4 MB | 7.9 MB | 15.8 MB (4 MiB × 4) |
| full | 20,000 | 140,000 | 5.188 s | 4.40 s | 37.06 | 3.5 MB | 8.3 MB | 16.4 MB (4 MiB × 4) |
| operational + unreachable collector | 50,000 | 350,000 | 9.057 s | 7.98 s | 25.88 | 3.7 MB | 10.4 MB | 3.48 MB + 262,411 B spool |

`diagnosticsDropped` was 0 in every run. In the unreachable-collector run:

- `telemetryDropped`: 246,489 of 350,000 synthetic events;
- `telemetryFailures`: 4 (1 s → 30 s backoff);
- spool stayed bounded at 262,411 B (< 512 KiB);
- the benchmark caller itself still returned in 9.1 s for 350,000 events.

The 70% drop is expected for an artificial 38 k events/s burst while the
collector is down. Real paired-device traffic is orders of magnitude lower.
The important property is that the caller is not blocked and Zigbee/MQTT are
not coupled to the shipper.

## Interpretation

- Operational mode adds roughly 24 µs/event on this CPU versus `off`.
- At 10 events/s this is about 0.024% of one core; at 1,000 events/s about
  2.4% of one core.
- The local writer is the dominant cost; rotation caps the on-disk footprint.
- Unreachable telemetry adds a bounded spool and a separate dropped counter,
  not a bridge stall.

This is **not** a HIL measurement of a real Zigbee network. It is an offline
mock-traffic measurement on the target CPU. Real RSS/VmSize/latency with the
full bridge must still be recorded during the approved HIL window.
