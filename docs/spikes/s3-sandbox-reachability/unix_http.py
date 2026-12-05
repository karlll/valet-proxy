#!/usr/bin/env python3
"""Spike S3: a minimal HTTP server on a Unix socket, standing in for a socket
listener valet does not have yet. Answers any GET with a small JSON body and logs
each request. Usage: python3 unix_http.py <socket path>
"""
import os, socketserver, sys
from http.server import BaseHTTPRequestHandler
class H(BaseHTTPRequestHandler):
    def do_GET(self):
        b=b'{"via":"unix socket on the Mac"}\n'
        self.send_response(200); self.send_header("content-length",str(len(b))); self.end_headers(); self.wfile.write(b)
    def log_message(self,*a): print("unix server got", self.requestline, "Host:", self.headers.get("host"), flush=True)
class S(socketserver.ThreadingMixIn, socketserver.UnixStreamServer): pass
p=sys.argv[1]
if os.path.exists(p): os.unlink(p)
S(p, H).serve_forever()
