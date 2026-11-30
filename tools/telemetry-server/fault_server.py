#!/usr/bin/env python3
"""Fault-injection HTTPS endpoint for telemetry tests.

Modes:
- `error`  — returns HTTP 500 immediately;
- `slow`   — delays the response (default 30 s) so the client read timeout fires;
- `reset`  — closes the TLS connection without an HTTP response.

It uses the committed test certificate, accepts any bearer token and never
touches the real collector directory.
"""

import argparse
import ssl
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class Handler(BaseHTTPRequestHandler):
    mode = "error"
    delay = 30.0

    def do_POST(self):
        if self.mode == "reset":
            self.close_connection = True
            return
        length = int(self.headers.get("Content-Length", "0"))
        if length:
            self.rfile.read(length)
        if self.mode == "slow":
            time.sleep(self.delay)
        status = 500 if self.mode == "error" else 200
        body = b'{"mode":"' + self.mode.encode() + b'"}'
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--cert", required=True)
    parser.add_argument("--key", required=True)
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, required=True)
    parser.add_argument("--mode", choices=["error", "slow", "reset"], required=True)
    parser.add_argument("--delay", type=float, default=30.0)
    args = parser.parse_args()
    Handler.mode = args.mode
    Handler.delay = args.delay
    httpd = ThreadingHTTPServer((args.host, args.port), Handler)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(args.cert, args.key)
    httpd.socket = context.wrap_socket(httpd.socket, server_side=True)
    print(f"fault server {args.mode} on {args.host}:{args.port}", flush=True)
    try:
        httpd.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
