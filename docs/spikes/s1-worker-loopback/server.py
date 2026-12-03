#!/usr/bin/env python3
"""Spike S1: a throwaway stand-in for valet, to test calls from a waos dedicated worker.

Answers the way docs/PRD.md specifies (Host check, Origin check, preflight, token,
CORS headers on every response including errors) and returns a fake SSE stream.
It logs every request, with the headers the browser sent, and when a streaming client
disconnects. No upstream, no real key. Python 3 standard library only.

    python3 docs/spikes/s1-worker-loopback/server.py

Routes:
    GET  /spike/ping              simple CORS request, no preflight, no token
    POST /v1/chat/completions     token "spike-token"; {"stream": true} gives SSE
    POST /v1/nocors               always 401 *without* CORS headers (the contrast case)
"""

import json
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ADDRESS = ("127.0.0.1", 8080)
HOSTS = {"127.0.0.1:8080"}
ORIGINS = {"https://waos.computer", "http://localhost:5173"}
TOKEN = "spike-token"
ALLOW_HEADERS = "authorization, content-type"
EXPOSE_HEADERS = "retry-after, x-ratelimit-remaining, x-ratelimit-reset"
PREFLIGHT_PATHS = {"/v1/chat/completions", "/v1/nocors"}
CHUNKS = 10
CHUNK_INTERVAL = 0.5  # seconds

START = time.monotonic()


def log(msg):
    print(f"[{time.monotonic() - START:8.3f}s] {msg}", flush=True)


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):  # silence the default access log
        pass

    # -- helpers ------------------------------------------------------------

    def log_request_headers(self):
        shown = []
        for name, value in self.headers.items():
            if name.lower() == "authorization":
                value = "Bearer <redacted>" if value != f"Bearer {TOKEN}" else "Bearer spike-token"
            shown.append(f"{name}: {value}")
        log(f"{self.command} {self.path}\n    " + "\n    ".join(shown))

    def origin(self):
        return self.headers.get("Origin")

    def cors_headers(self):
        o = self.origin()
        if o in ORIGINS:
            self.send_header("Access-Control-Allow-Origin", o)
            self.send_header("Vary", "Origin")
            self.send_header("Access-Control-Expose-Headers", EXPOSE_HEADERS)

    def send_json(self, status, obj, cors=True):
        body = json.dumps(obj).encode() + b"\n"
        self.send_response(status)
        if cors:
            self.cors_headers()
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
        log(f"  -> {status}{'' if cors else ' (no CORS headers)'}")

    def refuse_plain(self, status, text):
        body = text.encode() + b"\n"
        self.send_response(status)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
        log(f"  -> {status} {text}")

    def read_body(self):
        n = int(self.headers.get("Content-Length") or 0)
        return self.rfile.read(n) if n else b""

    def pre_checks(self):
        """Host, then Origin (PRD S12). Returns True if the request may continue."""
        host = self.headers.get("Host")
        if host not in HOSTS:
            self.refuse_plain(421, f"misdirected: use {sorted(HOSTS)[0]}")
            return False
        o = self.origin()
        if o is not None and o not in ORIGINS:
            log(f"  refused origin {o!r}")
            self.refuse_plain(403, "origin not allowed")
            return False
        return True

    # -- routes -------------------------------------------------------------

    def do_OPTIONS(self):
        self.log_request_headers()
        o = self.origin()
        method = self.headers.get("Access-Control-Request-Method")
        if (self.headers.get("Host") not in HOSTS or o not in ORIGINS
                or self.path not in PREFLIGHT_PATHS or method != "POST"):
            log(f"  refused preflight: origin={o!r} path={self.path} method={method!r} "
                f"headers={self.headers.get('Access-Control-Request-Headers')!r}")
            self.refuse_plain(403, "preflight refused")
            return
        self.send_response(204)
        self.send_header("Access-Control-Allow-Origin", o)
        self.send_header("Access-Control-Allow-Methods", "GET, POST")
        self.send_header("Access-Control-Allow-Headers", ALLOW_HEADERS)
        self.send_header("Access-Control-Max-Age", "600")
        self.send_header("Vary", "Origin")
        if self.headers.get("Access-Control-Request-Private-Network") == "true":
            self.send_header("Access-Control-Allow-Private-Network", "true")
            log("  (preflight asked for Private Network Access; allowed)")
        self.send_header("Content-Length", "0")
        self.end_headers()
        log("  -> 204 preflight allowed")

    def do_GET(self):
        self.log_request_headers()
        if not self.pre_checks():
            return
        if self.path != "/spike/ping":
            self.send_json(404, {"error": {"message": "not found", "type": "invalid_request_error"}})
            return
        body = b"pong from the S1 spike server\n"
        self.send_response(200)
        self.cors_headers()
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
        log("  -> 200 pong")

    def do_POST(self):
        self.log_request_headers()
        if not self.pre_checks():
            return
        raw = self.read_body()
        if self.path == "/v1/nocors":
            self.send_json(401, {"error": {"message": "invalid token", "type": "invalid_request_error"}},
                           cors=False)
            return
        if self.path != "/v1/chat/completions":
            self.send_json(404, {"error": {"message": "not found", "type": "invalid_request_error"}})
            return
        if self.headers.get("Authorization") != f"Bearer {TOKEN}":
            self.send_json(401, {"error": {"message": "invalid proxy token",
                                           "type": "invalid_request_error", "code": "invalid_api_key"}})
            return
        try:
            req = json.loads(raw or b"{}")
        except ValueError:
            self.send_json(400, {"error": {"message": "body is not JSON", "type": "invalid_request_error"}})
            return
        if req.get("stream"):
            self.stream_sse()
        else:
            self.send_json(200, {"id": "spike", "object": "chat.completion", "choices": [
                {"index": 0, "message": {"role": "assistant", "content": "hello (not streamed)"},
                 "finish_reason": "stop"}]})

    def stream_sse(self):
        self.send_response(200)
        self.cors_headers()
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Cache-Control", "no-cache")
        self.send_header("Transfer-Encoding", "chunked")
        self.end_headers()
        log("  -> 200 streaming")

        def chunk(data):
            self.wfile.write(f"{len(data):x}\r\n".encode() + data + b"\r\n")
            self.wfile.flush()

        sent = 0
        try:
            for i in range(CHUNKS):
                delta = {"id": "spike", "object": "chat.completion.chunk", "choices": [
                    {"index": 0, "delta": {"content": f"chunk {i + 1}/{CHUNKS} "}}]}
                chunk(f"data: {json.dumps(delta)}\n\n".encode())
                sent += 1
                log(f"  sent chunk {sent}")
                time.sleep(CHUNK_INTERVAL)
            chunk(b"data: [DONE]\n\n")
            chunk(b"")  # end of chunked body
            log("  stream complete")
        except (BrokenPipeError, ConnectionResetError) as e:
            log(f"  CLIENT DISCONNECTED after {sent} chunks ({type(e).__name__})")
            self.close_connection = True


def main():
    server = ThreadingHTTPServer(ADDRESS, Handler)
    log(f"S1 spike server on http://{ADDRESS[0]}:{ADDRESS[1]}  origins={sorted(ORIGINS)}  token={TOKEN}")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    sys.exit(main())
