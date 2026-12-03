# Remote telemetry collector

Small, dependency-free HTTPS NDJSON collector for `zigbee2mqtt-rs`. It is
deliberately separate from the bridge: a collector outage can never stop
Zigbee, MQTT or the converter runtime.

## Contract

| Method | Path | Auth | Purpose |
|---|---|---|---|
| POST | `/v1/events` | Bearer | bounded NDJSON batch (max 16 MiB, 64 KiB batches from the bridge) |
| GET | `/healthz` | none | liveness |
| GET | `/v1/sessions` | Bearer | session names, files, bytes, mtime |
| GET | `/v1/events?session=&from=&to=&type=&ieee=` | Bearer | interval/filter export |

The bridge writes batches to `<dir>/<session>/events-YYYYMMDD.ndjson`. A
session id is generated per process (`z2m-<pid>-<epoch_ms>`) or supplied by
`Z2M_DIAGNOSTICS_SESSION`; the bridge service may set a stable value from the
boot id.

## Bridge configuration

```sh
Z2M_DIAGNOSTICS=/var/log/zigbee2mqtt-rs/diagnostics.ndjson
Z2M_DIAGNOSTICS_LEVEL=operational
Z2M_DIAGNOSTICS_MAX_BYTES=4194304
Z2M_DIAGNOSTICS_ROTATIONS=3
Z2M_DIAGNOSTICS_RETENTION_DAYS=7
Z2M_TELEMETRY_URL=https://logs.example.net/v1/events
Z2M_TELEMETRY_TOKEN_FILE=/etc/zigbee2mqtt-rs/telemetry.token
Z2M_TELEMETRY_CA=/etc/ssl/certs/logs-ca.pem
Z2M_TELEMETRY_SPOOL=/tmp/z2m-telemetry.spool
Z2M_TELEMETRY_MAX_BYTES=524288
```

`Z2M_DIAGNOSTICS_LEVEL` and the selected IEEE list can be changed at runtime
without a bridge restart by rewriting the control file
`Z2M_DIAGNOSTICS_CONTROL`:

```json
{"level": "extended", "ieee": ["0xa4c13887bf43cc0f"], "until": 1796020000000}
```

- `operational` (default): definitions, decoded/published state, health,
  lifecycle, MQTT state, process/runtime snapshots.
- `extended`: adds raw ZCL payloads and host/converter calls for the listed
  IEEEs (or all devices when `level` is `full`).
- `full`: all frames and ZNP bytes, bounded by `until` and
  `Z2M_DIAGNOSTICS_MAX_EXTENDED` (default 200,000 extended events).

No event is written or shipped unless `Z2M_DIAGNOSTICS` or the legacy
`Z2M_HIL_EVIDENCE` is set.

## Install on the external server

```sh
install -d /var/lib/z2m-telemetry /etc/z2m-telemetry
install -m 0600 server.crt server.key /etc/z2m-telemetry/
printf 'Z2M_TELEMETRY_TOKEN=%s\n' "$(openssl rand -hex 32)" > /etc/z2m-telemetry/token.env
chmod 0600 /etc/z2m-telemetry/token.env
install -m 0644 z2m-telemetry.service /etc/systemd/system/
systemctl daemon-reload && systemctl enable --now z2m-telemetry
```

Use a trusted certificate (Let's Encrypt or an internal CA). The Rust client
accepts native roots plus `Z2M_TELEMETRY_CA`; it refuses plain `http://`.

## Failure behaviour

- The bridge enqueues with `try_send` into a 4096-line channel and a 2048-line
  shipper queue; full queues increment `telemetry_dropped`.
- The shipper keeps at most `Z2M_TELEMETRY_MAX_BYTES` on local disk (default
  512 KiB) and retries with 1 s → 30 s exponential backoff.
- A failed POST never blocks Zigbee RX/TX, MQTT or the converter worker.
- Dropped telemetry and written/shipped/failure counters are emitted in the
  periodic `runtime` snapshot.
- Successful `POST /v1/events` and `GET /healthz` requests are not written to
  the access log; rejected requests (4xx/5xx) and other endpoints still are.

## Export

```sh
Z2M_TELEMETRY_TOKEN=... python3 export.py --url https://logs.example/v1 \
  --session z2m-1234-... --from 1796000000000 --to 1796003600000 \
  --out /tmp/diag.tar.gz
```

The archive contains `manifest.json`, `events.ndjson`, `frames.ndjson`,
`fixture.json` and a replay README. It never contains network keys, MQTT
credentials or `configuration.yaml`.
