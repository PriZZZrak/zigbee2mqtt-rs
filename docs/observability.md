# Remote observability

Status: implemented behind the opt-in `telemetry` Cargo feature in
`crates/z2m-rs/src/util/hil_evidence/` (`mod.rs` facade, `telemetry.rs` backend),
with hooks in the existing ZNP transport, MQTT client, receive/publish path and
converter dispatcher. The collector server and export tool live in
`tools/telemetry-server/`.

The shipped `0.1.2` product build does **not** compile this backend: without
`--features telemetry` the facade is a no-op and the binary contains no
diagnostics or telemetry code. Release candidates (`*-rc*` tags) enable the
feature for the validation window. Run the tests explicitly:

```sh
cargo test -p z2m-rs --features telemetry --test telemetry_https
cargo test -p z2m-rs --features telemetry --test telemetry_outage
cargo test -p z2m-rs --features telemetry --test telemetry_faults
```

The recorder extends the existing HIL evidence recorder; it does not create a
second Zigbee frame path. `Z2M_HIL_EVIDENCE` remains a supported alias.

## Event stream

Every line is NDJSON with `at` (epoch ms), `type`, `session`, `seq` and
optional `ieee`. Secrets are redacted recursively before the line is written
or shipped; full `configuration.yaml` is never captured. Payload strings are
truncated at 16 KiB.

| type | level | contents |
|---|---|---|
| `lifecycle` | operational | start/stop/panic/start failure, PID, data path, version |
| `bridge_state` | operational | bridge/coordinator state transitions |
| `definition` / `definition_identity` | operational | model/vendor; file, index, model, vendor, whiteLabel, fingerprint with endpoints |
| `frame` | operational (raw/data at extended) | IEEE, endpoint, cluster, messageType, TSN, manufacturerCode, rawData, decoded data |
| `decoded` / `publish` | operational | decoded state and MQTT payload |
| `mqtt_in` / `mqtt_out` / `mqtt_state` | operational | topic, payload, QoS, retain, connect/error |
| `health` | operational | `bridge/health` payload |
| `runtime` | operational | RSS, VmSize, JS heap, jobs, timers, queue depth/backpressure, GC, dropped/written/shipped/failure counters; every 60 s |
| `error` | operational | fromZigbee/host/stage errors |
| `host_request` / `host_result` | extended | ZCL/ZDO host operation and result with correlation id |
| `converter_call` | extended | fromZigbee/toZigbee/configure/onEvent and key |
| `znp_frame` | full | raw serial/TCP bytes, `rx`/`tx` |
| `znp_message` | extended | decoded ZNP subsystem/command/payload |

`panic` lifecycle records also cover panics caught at a handler or codec
boundary (for example an unknown ZCL command from an already removed device),
so it is not by itself evidence of a process crash; see `ZCL-001` in the
backlog before treating it as one.

The ZNP hooks are two function pointers in
`zigbee-apiarist::utils::diagnostics`; with no observer the hot path is one
relaxed atomic load. MQTT and frame hooks are no-ops when diagnostics are
disabled.

## Levels without restart

The writer reloads `Z2M_DIAGNOSTICS_CONTROL` every five seconds:

```json
{"level": "extended", "ieee": ["0xa4c13887bf43cc0f"], "until": 1796020000000}
```

- `off`
- `operational` (default; no raw payloads)
- `extended` (selected IEEE only; an empty list records no raw ZCL/host
  traffic, while a `full` level records all devices)
- `full` (all raw ZNP frames and messages)

`until` bounds a temporary full trace by time. `Z2M_DIAGNOSTICS_MAX_EXTENDED`
(default 200,000) bounds it by volume; the counter resets when the control file
changes. This makes a temporary full trace bounded in both dimensions.

## Delivery guarantees

- bridge thread → 4096-line channel (`try_send`, never blocks);
- writer → 2048-line shipper queue (`try_send`, never blocks);
- shipper batches up to 64 KiB, HTTPS POST with Bearer token and 10 s
  connect/read/write timeouts; the token may come from
  `Z2M_TELEMETRY_TOKEN_FILE` so it never appears in the conffile or command
  line;
- on failure: bounded local spool (`Z2M_TELEMETRY_MAX_BYTES`, default 512 KiB),
  exponential backoff 1 s → 30 s, no overlay growth;
- the spool trim keeps the newest complete lines and only resumes after a
  newline, so a Cyrillic/multi-byte payload cannot split a character. Routerich
  rc20 evidence (2026-12-04): the previous byte slice panicked with `start byte
  index ... is not a char boundary` while the collector was unreachable and
  stopped telemetry shipping; `trim_spool` has a regression test;
- a collector outage never stops Zigbee, MQTT or converters;
- `dropped`, `telemetry_dropped`, `diagnostics_written`, `telemetry_shipped`
  and `telemetry_failures` are separate counters in `runtime`.

The collector stores `<session>/events-YYYYMMDD.ndjson`, prunes by
`--retention-days` and caps a session with `--max-session-bytes`. `GET
/v1/events` filters by session/time/type/IEEE for incident selection;
`export.py` creates a replay package.

## Resource expectations

- Operational mode: one line per decoded/published frame plus a 60 s snapshot;
  no raw hex, no per-frame allocation when disabled.
- Extended mode: adds one line per host operation and raw ZCL data for the
  selected IEEE.
- Full mode: adds raw ZNP RX/TX chunks; set `until` and a small IEEE scope.
- Local file: rotates `.1..N` (default 3) at 4 MiB; the oldest file is removed.
  Put the file on tmpfs or a host with enough flash; never leave full mode
  running indefinitely.

Routerich overhead was measured on 2026-11-30 with offline mock traffic; the
result is recorded in
[`2026-11-30-diagnostics-overhead.md`](hil/2026-11-30-diagnostics-overhead.md).
This is not a live Zigbee HIL measurement.

Offline verification (2026-11-30):

- `cargo test -p z2m-rs --test telemetry_https` — real Python HTTPS collector,
  Bearer auth, `publish`/`error`/`mqtt_in`/`mqtt_out`/`frame`/`znp_frame`,
  raw hex at full level, secret redaction in nested objects and MQTT payloads;
- `cargo test -p z2m-rs --test telemetry_outage` — closed collector port, 500
  events, caller returns in < 2 s and the local file receives all events;
- `cargo test -p z2m-rs --test telemetry_faults` — slow collector (response
  delayed beyond the client timeout) and HTTP 500 collector; both cases keep
  the caller non-blocking and preserve all 500 local events;
- `cargo test -p z2m-rs --lib util::hil_evidence` — redaction, UTF-8
  truncation, HTTPS-only parsing, bounded rotation.

Real export chain (mock traffic, no live Zigbee):

1. `converter_differential --trace` with `Z2M_DIAGNOSTICS_LEVEL=full` emitted
   `definition_identity`, `frame`, `decoded`, `publish`, `converter_call` and
   host events through the real recorder;
2. `export.py` produced `manifest.json`, `events.ndjson`, `frames.ndjson` and
   `fixture.json`;
3. the Virtual Node replayed the exported `fixture.json` and the Rust replay
   read the same file;
4. `diff.mjs` returned `MATCH` (2 replayable frames, 0 differences); the
   set-only call was explicitly skipped because the trace carries no inbound
   frame.

Routerich target measurement (offline mock traffic, not HIL) is recorded in
[`2026-11-30-diagnostics-overhead.md`](hil/2026-11-30-diagnostics-overhead.md):
operational adds about 24 µs/event on the target CPU, peak RSS 2.8 MB / VmSize
7.4 MB for the benchmark, 0 dropped local events; an unreachable collector
kept the caller non-blocking, bounded the spool at 262 KB and reported
`telemetryDropped` separately.

## Secret handling

Redacted keys include `network_key`, `networkkey`, `pan_key`, `install_code`,
`link_key`, `tc_key`, `password`, `token`, `api_key`, `private_key`,
`authorization`, `mqtt_user`, `mqtt_password`. PAN/channel and hashes are not
secret. The exporter re-uses the already redacted stream and never reads
`ref/configuration.yaml`.
