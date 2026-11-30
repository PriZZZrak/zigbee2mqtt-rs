#!/usr/bin/env python3
"""Export a bounded diagnostics package from the telemetry collector.

The package is suitable for offline replay: it keeps the redacted NDJSON
events plus a manifest, frame projection, counts and a fixture skeleton. The
bridge already redacts network keys, MQTT credentials and tokens; this tool
does not re-enable them and never reads configuration.yaml.

Local directory mode (no network):

  python3 export.py --dir /var/lib/z2m-telemetry --session z2m-... \
      --from 1700000000000 --to 1700003600000 --out /tmp/diag.tar.gz

HTTPS collector mode:

  Z2M_TELEMETRY_TOKEN=... python3 export.py --url https://logs.example/v1 \
      --ca ca.pem --session z2m-... --out /tmp/diag.tar.gz
"""

import argparse
import hashlib
import io
import json
import os
import tarfile
import time
from pathlib import Path
from urllib.parse import urlencode
from urllib.request import Request, urlopen


def parse_time(value, fallback):
    if value is None:
        return fallback
    value = str(value)
    if value.isdigit():
        return int(value)
    return int(float(value) * 1000)


def read_local(root, session, start, end):
    lines = []
    for entry in sorted((Path(root) / session).glob("events-*.ndjson")):
        with entry.open(encoding="utf-8") as handle:
            for raw in handle:
                raw = raw.strip()
                if not raw:
                    continue
                try:
                    value = json.loads(raw)
                except json.JSONDecodeError:
                    continue
                at = value.get("at", 0)
                if isinstance(at, (int, float)) and start <= at <= end:
                    lines.append(value)
    return lines


def read_remote(base, token, ca, session, start, end, wanted_type, wanted_ieee):
    query = {"session": session, "from": start, "to": end}
    if wanted_type:
        query["type"] = wanted_type
    if wanted_ieee:
        query["ieee"] = wanted_ieee
    url = f"{base.rstrip('/')}/events?{urlencode(query)}"
    request = Request(url, headers={"Authorization": f"Bearer {token}"})
    context = None
    if ca:
        import ssl

        context = ssl.create_default_context(cafile=ca)
    with urlopen(request, context=context, timeout=60) as response:
        body = response.read().decode()
    result = []
    for raw in body.splitlines():
        raw = raw.strip()
        if raw:
            result.append(json.loads(raw))
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--dir")
    parser.add_argument("--url")
    parser.add_argument("--ca")
    parser.add_argument("--token", default=os.environ.get("Z2M_TELEMETRY_TOKEN", ""))
    parser.add_argument("--session", required=True)
    parser.add_argument("--from", dest="from_time")
    parser.add_argument("--to", dest="to_time")
    parser.add_argument("--type", dest="event_type")
    parser.add_argument("--ieee")
    parser.add_argument("--out", required=True)
    args = parser.parse_args()

    end = parse_time(args.to_time, int(time.time() * 1000))
    start = parse_time(args.from_time, end - 24 * 3600 * 1000)
    if args.dir:
        events = read_local(args.dir, args.session, start, end)
    elif args.url:
        if not args.token:
            parser.error("--token or Z2M_TELEMETRY_TOKEN is required for --url")
        events = read_remote(
            args.url,
            args.token,
            args.ca,
            args.session,
            start,
            end,
            args.event_type,
            args.ieee,
        )
    else:
        parser.error("either --dir or --url is required")

    if args.event_type:
        events = [event for event in events if event.get("type") == args.event_type]
    if args.ieee:
        events = [
            event
            for event in events
            if str(event.get("ieee", "")).lower() == args.ieee.lower()
        ]
    events.sort(key=lambda event: (event.get("at", 0), event.get("seq", 0)))

    counts = {}
    for event in events:
        kind = str(event.get("type", "unknown"))
        counts[kind] = counts.get(kind, 0) + 1
    frames = [
        event
        for event in events
        if event.get("type") in ("frame", "znp_frame", "znp_message", "host_request", "mqtt_in")
    ]
    versions = {}
    for event in events:
        if event.get("type") == "lifecycle" and event.get("event") == "start":
            versions = event.get("details", {})
            break

    event_bytes = "".join(
        json.dumps(event, separators=(",", ":"), ensure_ascii=False) + "\n" for event in events
    ).encode()
    frame_bytes = "".join(
        json.dumps(event, separators=(",", ":"), ensure_ascii=False) + "\n" for event in frames
    ).encode()
    manifest = {
        "format": "z2m-rs-diagnostics/1",
        "createdAt": int(time.time() * 1000),
        "session": args.session,
        "from": start,
        "to": end,
        "filters": {"type": args.event_type, "ieee": args.ieee},
        "counts": counts,
        "events": len(events),
        "frames": len(frames),
        "versions": versions,
        "sha256": {
            "events.ndjson": hashlib.sha256(event_bytes).hexdigest(),
            "frames.ndjson": hashlib.sha256(frame_bytes).hexdigest(),
        },
        "redaction": "bridge-side redaction; network keys/tokens are <redacted>",
    }
    fixture = {
        "format": "z2m-rs-trace-fixture/1",
        "session": args.session,
        "from": start,
        "to": end,
        "manifest": manifest,
        "events": events,
    }
    readme = f"""# zigbee2mqtt-rs diagnostics package

Session: `{args.session}`
Window: `{start}` .. `{end}` (epoch ms)
Events: {len(events)}; frame/host projection: {len(frames)}

This package was exported from redacted bridge telemetry. It contains no
network key, MQTT credential or full `configuration.yaml`.

Replay with the pinned Virtual Node oracle:

```sh
node tools/virtual-node/run.mjs --fixture fixture.json --out node-result.json
# Rust side: cargo run -p z2m-rs --bin converter_differential -- \\
#   --fixture fixture.json --out rust-result.json
node tools/virtual-node/diff.mjs rust-result.json node-result.json
```

Treat only known non-deterministic fields (timestamps, latency, timer ids) as
normalized. Functional differences must not be hidden.
"""
    out_path = Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    with tarfile.open(out_path, "w:gz") as archive:
        def add(name, data):
            info = tarfile.TarInfo(name)
            info.size = len(data)
            info.mtime = int(time.time())
            archive.addfile(info, io.BytesIO(data))

        add("manifest.json", json.dumps(manifest, indent=2).encode())
        add("events.ndjson", event_bytes)
        add("frames.ndjson", frame_bytes)
        add("fixture.json", json.dumps(fixture, separators=(",", ":")).encode())
        add("README.md", readme.encode())
    print(out_path)


if __name__ == "__main__":
    main()
