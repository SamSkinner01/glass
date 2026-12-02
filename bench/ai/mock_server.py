#!/usr/bin/env python3
"""Mock JSON API server for the Glass AI-authoring benchmark (Python stdlib only).

Usage:
    mock_server.py --routes tasks/<id>/mock.json [--port 0] [--host 127.0.0.1]

Binds to HOST:PORT (port 0 picks a free port), then prints one line

    MOCK_PORT <port>

to stdout and serves until killed. The harness (`bench/ai/run`) starts one
server per test run, so state such as response sequences starts fresh each
time, and passes `BENCH_MOCK_URL=http://127.0.0.1:<port>` to the tests.

Routes file format (see README.md, "Mock server"):

    {"routes": [
        {"method": "GET", "path": "/users/ada/repos",
         "query": {"page": "2"},                    # optional; must all match
         "match_json": {...}, "match_headers": {...},  # optional; else try the next route
         "require_headers": {"authorization": "Bearer t"},  # optional; else 401
         "expect_json": {...},                      # optional; body must equal; else 400
         "status": 200, "json": [...],              # or "text": "raw body"
         "headers": {"x-extra": "1"},               # optional response headers
         "delay_ms": 50,                            # optional
         "group": "items"},                         # optional; counted in /__stats
        {"method": "GET", "path": "/flaky",
         "responses": [{"status": 503, "json": {}}, {"status": 200, "json": {"ok": true}}]}
    ]}

`responses` returns its entries in order, one per matching request, and then
repeats the last one. The first route that matches (method, path, query,
match_json, match_headers) wins; require_headers and expect_json are checked
only after a route matched, and fail with 401 or 400; unmatched requests get 404 {"error": "no route"}. `GET /__stats`
returns {"<group>": {"requests": n, "max_in_flight": m}, ...}.
"""

import argparse
import json
import sys
import threading
import time
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


_NO_JSON = object()


class State:
    def __init__(self, routes):
        self.routes = routes
        self.lock = threading.Lock()
        self.calls = {}  # route index -> number of matching requests so far
        self.groups = {}  # group -> {"requests", "in_flight", "max_in_flight"}

    def next_response(self, index, route):
        with self.lock:
            n = self.calls.get(index, 0)
            self.calls[index] = n + 1
        seq = route.get("responses")
        if seq:
            return seq[min(n, len(seq) - 1)]
        return route

    def enter(self, group):
        if not group:
            return
        with self.lock:
            g = self.groups.setdefault(group, {"requests": 0, "in_flight": 0, "max_in_flight": 0})
            g["requests"] += 1
            g["in_flight"] += 1
            g["max_in_flight"] = max(g["max_in_flight"], g["in_flight"])

    def leave(self, group):
        if not group:
            return
        with self.lock:
            self.groups[group]["in_flight"] -= 1

    def stats(self):
        with self.lock:
            return {k: {"requests": v["requests"], "max_in_flight": v["max_in_flight"]} for k, v in self.groups.items()}


def make_handler(state):
    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, fmt, *args):  # keep test output clean
            pass

        def _send(self, status, body, content_type="application/json", headers=None):
            data = body.encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(len(data)))
            for k, v in (headers or {}).items():
                self.send_header(k, v)
            self.end_headers()
            self.wfile.write(data)

        def _handle(self, method):
            parsed = urllib.parse.urlsplit(self.path)
            path = urllib.parse.unquote(parsed.path)
            query = {k: v[0] for k, v in urllib.parse.parse_qs(parsed.query, keep_blank_values=True).items()}
            length = int(self.headers.get("Content-Length") or 0)
            raw_body = self.rfile.read(length) if length else b""

            if method == "GET" and path == "/__stats":
                self._send(200, json.dumps(state.stats()))
                return

            try:
                body_json = json.loads(raw_body.decode("utf-8")) if raw_body else None
            except (ValueError, UnicodeDecodeError):
                body_json = _NO_JSON
            for index, route in enumerate(state.routes):
                if route.get("method", "GET").upper() != method:
                    continue
                if route.get("path") != path:
                    continue
                want_q = route.get("query") or {}
                if any(query.get(k) != str(v) for k, v in want_q.items()):
                    continue
                if "match_json" in route and body_json != route["match_json"]:
                    continue
                if any(self.headers.get(k) != v for k, v in (route.get("match_headers") or {}).items()):
                    continue
                self._respond(index, route, raw_body)
                return
            self._send(404, json.dumps({"error": "no route", "method": method, "path": path}))

        def _respond(self, index, route, raw_body):
            group = route.get("group")
            state.enter(group)
            try:
                for name, value in (route.get("require_headers") or {}).items():
                    if self.headers.get(name) != value:
                        self._send(401, json.dumps({"error": "unauthorized"}))
                        return
                if "expect_json" in route:
                    try:
                        got = json.loads(raw_body.decode("utf-8") or "null")
                    except (ValueError, UnicodeDecodeError):
                        got = object()
                    if got != route["expect_json"]:
                        self._send(400, json.dumps({"error": "unexpected body"}))
                        return
                resp = state.next_response(index, route)
                delay = resp.get("delay_ms", route.get("delay_ms", 0))
                if delay:
                    time.sleep(delay / 1000.0)
                status = resp.get("status", 200)
                headers = resp.get("headers", route.get("headers"))
                if "text" in resp:
                    self._send(status, resp["text"], "text/plain; charset=utf-8", headers)
                else:
                    self._send(status, json.dumps(resp.get("json")), "application/json", headers)
            finally:
                state.leave(group)

        def do_GET(self):
            self._handle("GET")

        def do_POST(self):
            self._handle("POST")

        def do_PUT(self):
            self._handle("PUT")

        def do_DELETE(self):
            self._handle("DELETE")

    return Handler


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--routes", required=True, help="routes JSON file")
    ap.add_argument("--port", type=int, default=0)
    ap.add_argument("--host", default="127.0.0.1")
    args = ap.parse_args(argv)
    with open(args.routes, encoding="utf-8") as f:
        routes = json.load(f)["routes"]
    server = ThreadingHTTPServer((args.host, args.port), make_handler(State(routes)))
    server.daemon_threads = True
    print(f"MOCK_PORT {server.server_address[1]}", flush=True)
    try:
        server.serve_forever(poll_interval=0.1)
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
