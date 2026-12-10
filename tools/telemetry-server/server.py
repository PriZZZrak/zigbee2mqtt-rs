#!/usr/bin/env python3
"""Persistent HTTPS NDJSON telemetry collector for zigbee2mqtt-rs.

Receives batches from the Rust bridge on POST /v1/events, authorized with
`Authorization: Bearer <token>`. Each line is stored under
<dir>/<session>/events-YYYYMMDD.ndjson. No production MQTT, Home Assistant or
Zigbee coordinator is contacted.

Read API (same bearer token):

  GET /healthz
  GET /v1/sessions
  GET /v1/events?session=...&from=<epoch_ms>&to=<epoch_ms>&type=...&ieee=...

Retention (`--retention-days` / `--retention-sessions`) removes whole
session files older than the window or beyond the newest N sessions; it runs
at startup and at most once per hour. `--max-session-bytes` caps one session
directory and drops the oldest day files first.

Usage:
  python3 server.py --cert server.crt --key server.key --token TOKEN \
      --dir /var/lib/z2m-telemetry --port 8443 --retention-days 30 \
      --retention-sessions 50
"""

import argparse
import hmac
import json
import os
import shutil
import ssl
import threading
import time
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlparse

WRITE_LOCK = threading.Lock()
PRUNE_LOCK = threading.Lock()
LAST_PRUNE = 0.0


def safe_session(value):
    return (
        "".join(character for character in str(value) if character.isalnum() or character in "-_.")
        or "unknown"
    )[:96]


def prune(root, retention_days, max_session_bytes, retention_sessions):
    global LAST_PRUNE
    now = time.time()
    with PRUNE_LOCK:
        if now - LAST_PRUNE < 3600:
            return
        LAST_PRUNE = now
    cutoff = now - retention_days * 86400 if retention_days > 0 else None
    for session in root.iterdir() if root.is_dir() else []:
        if not session.is_dir():
            continue
        files = sorted(
            (entry for entry in session.iterdir() if entry.is_file()),
            key=lambda entry: entry.stat().st_mtime,
        )
        total = sum(entry.stat().st_size for entry in files)
        for entry in files:
            stat = entry.stat()
            expired = cutoff is not None and stat.st_mtime < cutoff
            over = max_session_bytes > 0 and total > max_session_bytes
            if expired or over:
                try:
                    entry.unlink()
                except OSError:
                    continue
                total -= stat.st_size
        try:
            if not any(session.iterdir()):
                session.rmdir()
        except OSError:
            pass
    if retention_sessions > 0:
        sessions = [entry for entry in root.iterdir() if entry.is_dir()]
        sessions.sort(key=lambda entry: entry.stat().st_mtime, reverse=True)
        for old in sessions[retention_sessions:]:
            shutil.rmtree(old, ignore_errors=True)


class Handler(BaseHTTPRequestHandler):
    server_version = "z2m-telemetry/2"
    token = ""
    root = Path(".")
    retention_days = 0
    retention_sessions = 0
    max_session_bytes = 0

    def _authorized(self):
        expected = f"Bearer {self.token}".encode()
        supplied = self.headers.get("Authorization", "").encode()
        return bool(self.token) and hmac.compare_digest(expected, supplied)

    def log_request(self, code="-", size="-"):
        # Successful high-frequency ingest and health probes are intentionally
        # silent; runtime counters already account for accepted events. Keep
        # errors (401/400/413/500) and all other endpoints visible.
        if self.path == "/v1/events" and isinstance(code, int) and 200 <= code < 300:
            return
        if self.path == "/healthz" and code == 200:
            return
        super().log_request(code, size)

    def _reply(self, status, payload):
        body = json.dumps(payload).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def _reply_ndjson(self, lines):
        body = "".join(line + "\n" for line in lines).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/x-ndjson")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path == "/healthz":
            self._reply(200, {"ok": True})
            return
        if not self._authorized():
            self._reply(401, {"error": "unauthorized"})
            return
        parsed = urlparse(self.path)
        if parsed.path == "/v1/sessions":
            sessions = []
            for session in sorted(self.root.iterdir()) if self.root.is_dir() else []:
                if not session.is_dir():
                    continue
                files = sorted(session.glob("events-*.ndjson"))
                if not files:
                    continue
                sessions.append(
                    {
                        "session": session.name,
                        "files": [entry.name for entry in files],
                        "bytes": sum(entry.stat().st_size for entry in files),
                        "modified": max(entry.stat().st_mtime for entry in files),
                    }
                )
            self._reply(200, {"sessions": sessions})
            return
        if parsed.path == "/v1/events":
            query = parse_qs(parsed.query)
            names = query.get("session")
            if not names:
                self._reply(400, {"error": "session is required"})
                return
            session = safe_session(names[0])
            start = int(query.get("from", ["0"])[0] or 0)
            end = int(query.get("to", [str(2**63 - 1)])[0] or 2**63 - 1)
            wanted_type = (query.get("type") or [None])[0]
            wanted_ieee = ((query.get("ieee") or [None])[0] or "").lower() or None
            lines = []
            for entry in sorted((self.root / session).glob("events-*.ndjson")):
                try:
                    with entry.open(encoding="utf-8") as handle:
                        for raw_line in handle:
                            line = raw_line.strip()
                            if not line:
                                continue
                            try:
                                value = json.loads(line)
                            except json.JSONDecodeError:
                                continue
                            at = value.get("at", 0)
                            if not isinstance(at, (int, float)) or at < start or at > end:
                                continue
                            if wanted_type and value.get("type") != wanted_type:
                                continue
                            if (
                                wanted_ieee
                                and str(value.get("ieee", "")).lower() != wanted_ieee
                            ):
                                continue
                            lines.append(json.dumps(value, separators=(",", ":")))
                except OSError:
                    continue
            self._reply_ndjson(lines)
            return
        self._reply(404, {"error": "not found"})

    def do_POST(self):
        if self.path != "/v1/events":
            self._reply(404, {"error": "not found"})
            return
        if not self._authorized():
            self._reply(401, {"error": "unauthorized"})
            return
        length = int(self.headers.get("Content-Length", "0"))
        if length <= 0 or length > 16 * 1024 * 1024:
            self._reply(413, {"error": "bad payload size"})
            return
        raw = self.rfile.read(length)
        lines = []
        for line in raw.splitlines():
            line = line.strip()
            if not line:
                continue
            try:
                value = json.loads(line)
            except json.JSONDecodeError:
                self._reply(400, {"error": "invalid ndjson"})
                return
            lines.append(value)
        if not lines:
            self._reply(400, {"error": "empty batch"})
            return
        session = safe_session(lines[0].get("session") or "unknown")
        day = datetime.now(timezone.utc).strftime("%Y%m%d")
        target_dir = self.root / session
        target_dir.mkdir(parents=True, exist_ok=True)
        target = target_dir / f"events-{day}.ndjson"
        with WRITE_LOCK:
            with target.open("a", encoding="utf-8") as handle:
                for value in lines:
                    handle.write(json.dumps(value, separators=(",", ":")) + "\n")
        prune(self.root, self.retention_days, self.max_session_bytes, self.retention_sessions)
        self._reply(200, {"accepted": len(lines), "session": session})


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--cert", required=True)
    parser.add_argument("--key", required=True)
    parser.add_argument("--token", default=os.environ.get("Z2M_TELEMETRY_TOKEN", ""))
    parser.add_argument("--dir", required=True)
    parser.add_argument("--host", default="0.0.0.0")
    parser.add_argument("--port", type=int, default=8443)
    parser.add_argument("--retention-days", type=int, default=30)
    parser.add_argument("--retention-sessions", type=int, default=50)
    parser.add_argument("--max-session-bytes", type=int, default=256 * 1024 * 1024)
    args = parser.parse_args()
    if not args.token:
        parser.error("--token or Z2M_TELEMETRY_TOKEN is required")
    root = Path(args.dir)
    root.mkdir(parents=True, exist_ok=True)
    Handler.token = args.token
    Handler.root = root
    Handler.retention_days = args.retention_days
    Handler.retention_sessions = args.retention_sessions
    Handler.max_session_bytes = args.max_session_bytes
    prune(root, args.retention_days, args.max_session_bytes, args.retention_sessions)
    httpd = ThreadingHTTPServer((args.host, args.port), Handler)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(args.cert, args.key)
    httpd.socket = context.wrap_socket(httpd.socket, server_side=True)
    print(f"telemetry server listening on https://{args.host}:{args.port} -> {root}", flush=True)
    try:
        httpd.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
