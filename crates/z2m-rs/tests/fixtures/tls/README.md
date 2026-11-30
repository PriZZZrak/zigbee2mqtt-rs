# Test-only TLS material

These certificates are generated for the local telemetry integration test and
are not used by the bridge or the production collector. They are committed
because the test must run offline without an external CA.

- `ca.crt` / `ca.key` — test CA (CN `z2m-telemetry-test-ca`)
- `server.crt` / `server.key` — `localhost` + `127.0.0.1`, expires 2036

Do not reuse these keys outside `telemetry_https.rs`.
