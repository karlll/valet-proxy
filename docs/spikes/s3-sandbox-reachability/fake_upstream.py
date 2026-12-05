#!/usr/bin/env python3
"""Spike S3: a stand-in for OpenRouter, so valet can be reached from a sandbox
without real calls. Standard library only.

POST /api/v1/chat/completions: with "stream": true, 20 SSE chunks 0.25 s apart and
then [DONE]; otherwise one JSON body. Every request and a client that goes away
mid-stream are logged with timestamps, so cancellation can be seen.

Usage: python3 fake_upstream.py [port]   (default 18091, on 127.0.0.1)
"""
import json
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 18091


def log(msg):
    print(f"{time.strftime('%H:%M:%S')}.{int(time.time() * 1000) % 1000:03d} {msg}", flush=True)


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("content-length", 0)))
        req = json.loads(body or b"{}")
        log(f"upstream got {self.path} model={req.get('model')} stream={bool(req.get('stream'))}")
        if not req.get("stream"):
            out = json.dumps({"id": "fake", "choices": [{"message": {"content": "hi"}}]}).encode()
            self.send_response(200)
            self.send_header("content-type", "application/json")
            self.send_header("content-length", str(len(out)))
            self.end_headers()
            self.wfile.write(out)
            return
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.send_header("transfer-encoding", "chunked")
        self.end_headers()
        try:
            for i in range(20):
                self.chunk(f'data: {{"n":{i}}}\n\n')
                time.sleep(0.25)
            self.chunk("data: [DONE]\n\n")
            self.wfile.write(b"0\r\n\r\n")
            log("upstream stream finished")
        except (BrokenPipeError, ConnectionResetError):
            log(f"upstream CLIENT DISCONNECTED after {i + 1} chunks")

    def chunk(self, text):
        data = text.encode()
        self.wfile.write(f"{len(data):x}\r\n".encode() + data + b"\r\n")
        self.wfile.flush()


if __name__ == "__main__":
    log(f"fake upstream on 127.0.0.1:{PORT}")
    ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()
