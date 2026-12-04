#!/usr/bin/env python3
"""Check valet with the real OpenAI Python SDK (D25).

Five checks, each printing ``ok <name>`` or ``FAIL <name>: <error>``:

  chat            client.chat.completions.create(...)
  chat-stream     client.chat.completions.create(..., stream=True)
  responses       client.responses.create(...)
  responses-stream client.responses.create(..., stream=True)
  models          client.models.list()

The script exits 0 only if all five pass.

Self-contained mode (no arguments, no network): builds valet with ``cargo build``,
starts a fake OpenRouter on 127.0.0.1, makes a token with ``valet token new``, writes a
temporary config, runs ``target/debug/valet`` and points the SDK at it.

Against a running valet (the M1 exit demo, real OpenRouter):

    python scripts/sdk_check.py --base-url http://127.0.0.1:8080/v1 \\
        --token valet_... --model <model id>

The SDK is not part of the repo's toolchain. Run it from a throwaway venv:

    python3 -m venv /tmp/valet-sdk-venv
    /tmp/valet-sdk-venv/bin/pip install openai
    /tmp/valet-sdk-venv/bin/python scripts/sdk_check.py
"""

from __future__ import annotations

import argparse
import json
import os
import socket
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Callable, List, Optional, Tuple

REPO = Path(__file__).resolve().parent.parent

# The fake upstream accepts only this key, so a passing check also shows that valet
# swapped the proxy token for it.
FAKE_KEY = "sk-or-v1-SDKCHECKFAKEKEY-0123456789abcdef"
FAKE_MODEL = "fake/model"
FAKE_TEXT = "Hello from the fake upstream"
FAKE_MODELS = ["fake/model", "fake/other"]


# --------------------------------------------------------------------------- fake upstream


def _chat_json(model: str) -> dict:
    return {
        "id": "chatcmpl-fake",
        "object": "chat.completion",
        "created": 0,
        "model": model,
        "choices": [
            {
                "index": 0,
                "message": {"role": "assistant", "content": FAKE_TEXT},
                "finish_reason": "stop",
            }
        ],
        "usage": {"prompt_tokens": 1, "completion_tokens": 5, "total_tokens": 6},
    }


def _chat_chunk(model: str, delta: dict, finish: Optional[str] = None) -> dict:
    return {
        "id": "chatcmpl-fake",
        "object": "chat.completion.chunk",
        "created": 0,
        "model": model,
        "choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
    }


def _response_json(model: str, status: str, text: str) -> dict:
    output = []
    if text:
        output = [
            {
                "type": "message",
                "id": "msg_fake",
                "status": "completed",
                "role": "assistant",
                "content": [{"type": "output_text", "text": text, "annotations": []}],
            }
        ]
    return {
        "id": "resp_fake",
        "object": "response",
        "created_at": 0,
        "model": model,
        "status": status,
        "output": output,
        "parallel_tool_calls": False,
        "tool_choice": "auto",
        "tools": [],
        "error": None,
        "incomplete_details": None,
        "instructions": None,
        "metadata": {},
        "temperature": None,
        "top_p": None,
    }


class FakeUpstream(BaseHTTPRequestHandler):
    """Just enough of OpenRouter's API for the five checks."""

    protocol_version = "HTTP/1.1"

    def log_message(self, fmt: str, *args) -> None:  # quiet
        pass

    def _authorized(self) -> bool:
        if self.headers.get("Authorization") == f"Bearer {FAKE_KEY}":
            return True
        self._json(401, {"error": {"message": "fake upstream: wrong key", "code": 401}})
        return False

    def _json(self, status: int, body: dict) -> None:
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def _sse(self, events: List[Tuple[Optional[str], str]]) -> None:
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Cache-Control", "no-cache")
        self.send_header("Connection", "close")
        self.end_headers()
        # OpenRouter's keep-alive comment; SDKs must ignore it.
        self.wfile.write(b": OPENROUTER PROCESSING\n\n")
        self.wfile.flush()
        for event, data in events:
            frame = (f"event: {event}\n" if event else "") + f"data: {data}\n\n"
            self.wfile.write(frame.encode())
            self.wfile.flush()
            time.sleep(0.01)
        self.close_connection = True

    def do_GET(self) -> None:
        if not self._authorized():
            return
        if self.path.split("?")[0] == "/api/v1/models":
            self._json(200, {"data": [{"id": m, "object": "model", "created": 0,
                                       "owned_by": "fake"} for m in FAKE_MODELS]})
        else:
            self._json(404, {"error": {"message": f"fake upstream: no {self.path}"}})

    def do_POST(self) -> None:
        length = int(self.headers.get("Content-Length", "0"))
        raw = self.rfile.read(length)
        if not self._authorized():
            return
        try:
            body = json.loads(raw)
        except ValueError:
            self._json(400, {"error": {"message": "fake upstream: body is not JSON"}})
            return
        model = body.get("model", FAKE_MODEL)
        stream = bool(body.get("stream"))
        if self.path == "/api/v1/chat/completions":
            if not stream:
                self._json(200, _chat_json(model))
                return
            words = FAKE_TEXT.split(" ")
            events = [(None, json.dumps(_chat_chunk(model, {"role": "assistant", "content": ""})))]
            for i, w in enumerate(words):
                piece = w if i == 0 else " " + w
                events.append((None, json.dumps(_chat_chunk(model, {"content": piece}))))
            events.append((None, json.dumps(_chat_chunk(model, {}, "stop"))))
            events.append((None, "[DONE]"))
            self._sse(events)
        elif self.path == "/api/v1/responses":
            if not stream:
                self._json(200, _response_json(model, "completed", FAKE_TEXT))
                return
            seq = 0

            def ev(kind: str, **fields) -> Tuple[str, str]:
                nonlocal seq
                seq += 1
                return kind, json.dumps({"type": kind, "sequence_number": seq, **fields})

            events = [
                ev("response.created", response=_response_json(model, "in_progress", "")),
            ]
            words = FAKE_TEXT.split(" ")
            for i, w in enumerate(words):
                piece = w if i == 0 else " " + w
                events.append(ev("response.output_text.delta", item_id="msg_fake",
                                 output_index=0, content_index=0, delta=piece))
            events.append(ev("response.completed",
                             response=_response_json(model, "completed", FAKE_TEXT)))
            self._sse(events)
        else:
            self._json(404, {"error": {"message": f"fake upstream: no {self.path}"}})


# --------------------------------------------------------------------------- self-contained setup


def _free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def _wait_for_port(port: int, proc: subprocess.Popen, seconds: float = 10.0) -> None:
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if proc.poll() is not None:
            raise RuntimeError(f"valet exited with status {proc.returncode}")
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=0.2):
                return
        except OSError:
            time.sleep(0.05)
    raise RuntimeError(f"valet did not listen on port {port} within {seconds} s")


def _token_new(valet: Path, name: str) -> Tuple[str, str]:
    """Runs `valet token new`; returns (token, the [[client]] block)."""
    out = subprocess.run([str(valet), "token", "new", name], check=True,
                         capture_output=True, text=True).stdout
    token = next(line.strip() for line in out.splitlines()
                 if line.strip().startswith("valet_"))
    block = out[out.index("[[client]]"):]
    return token, block


class SelfContained:
    """Fake upstream + a valet built from this checkout, torn down on exit."""

    def __enter__(self) -> "SelfContained":
        print("building valet (cargo build) ...", flush=True)
        subprocess.run(["cargo", "build", "--quiet"], cwd=REPO, check=True)
        valet = REPO / "target" / "debug" / "valet"

        self.upstream = ThreadingHTTPServer(("127.0.0.1", 0), FakeUpstream)
        self.upstream.daemon_threads = True
        up_port = self.upstream.server_address[1]
        threading.Thread(target=self.upstream.serve_forever, daemon=True).start()

        self.token, block = _token_new(valet, "sdk-check")
        port = _free_port()
        self.tmp = tempfile.TemporaryDirectory(prefix="valet-sdk-check-")
        config = Path(self.tmp.name) / "valet.toml"
        config.write_text(
            f"""[[listen]]
address = "127.0.0.1:{port}"
hosts = ["127.0.0.1:{port}"]

[upstream]
base_url = "http://127.0.0.1:{up_port}/api/v1"
key_env = "VALET_SDK_CHECK_KEY"

{block}"""
        )
        self.log_path = Path(self.tmp.name) / "valet.log"
        self.log = open(self.log_path, "w")
        env = dict(os.environ, VALET_SDK_CHECK_KEY=FAKE_KEY)
        self.proc = subprocess.Popen([str(valet), "--config", str(config)],
                                     stdout=self.log, stderr=subprocess.STDOUT, env=env)
        try:
            _wait_for_port(port, self.proc)
        except Exception:
            self.__exit__(None, None, None)
            raise
        self.base_url = f"http://127.0.0.1:{port}/v1"
        return self

    def valet_log(self) -> str:
        self.log.flush()
        return self.log_path.read_text()

    def __exit__(self, *exc) -> None:
        self.proc.terminate()
        try:
            self.proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.proc.kill()
        self.log.close()
        self.upstream.shutdown()
        self.tmp.cleanup()


# --------------------------------------------------------------------------- the checks


def _expect_text(text: str, exact: Optional[str]) -> None:
    if exact is not None and text != exact:
        raise AssertionError(f"expected {exact!r}, got {text!r}")
    if not text.strip():
        raise AssertionError("empty reply")


def checks(client, model: str, exact: Optional[str], models: Optional[List[str]]
           ) -> List[Tuple[str, Callable[[], None]]]:
    messages = [{"role": "user", "content": "Say hello in five words."}]

    def chat() -> None:
        r = client.chat.completions.create(model=model, messages=messages)
        _expect_text(r.choices[0].message.content or "", exact)

    def chat_stream() -> None:
        parts = []
        for chunk in client.chat.completions.create(model=model, messages=messages,
                                                    stream=True):
            for choice in chunk.choices:
                if choice.delta and choice.delta.content:
                    parts.append(choice.delta.content)
        _expect_text("".join(parts), exact)

    def responses() -> None:
        r = client.responses.create(model=model, input="Say hello in five words.")
        _expect_text(r.output_text, exact)

    def responses_stream() -> None:
        parts, completed = [], False
        for event in client.responses.create(model=model, input="Say hello in five words.",
                                             stream=True):
            if event.type == "response.output_text.delta":
                parts.append(event.delta)
            elif event.type == "response.completed":
                completed = True
        if not completed:
            raise AssertionError("no response.completed event")
        _expect_text("".join(parts), exact)

    def models_list() -> None:
        ids = [m.id for m in client.models.list()]
        if not ids:
            raise AssertionError("empty model list")
        if models is not None and ids != models:
            raise AssertionError(f"expected {models}, got {ids}")

    return [
        ("chat", chat),
        ("chat-stream", chat_stream),
        ("responses", responses),
        ("responses-stream", responses_stream),
        ("models", models_list),
    ]


def run(base_url: str, token: str, model: str, exact: Optional[str],
        models: Optional[List[str]]) -> bool:
    from openai import OpenAI

    client = OpenAI(base_url=base_url, api_key=token, max_retries=0, timeout=120)
    all_ok = True
    for name, check in checks(client, model, exact, models):
        try:
            check()
            print(f"ok {name}", flush=True)
        except Exception as e:  # report every check, not just the first failure
            all_ok = False
            print(f"FAIL {name}: {type(e).__name__}: {e}", flush=True)
    return all_ok


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    p.add_argument("--base-url", help="a running valet, e.g. http://127.0.0.1:8080/v1")
    p.add_argument("--token", help="a proxy token for that valet")
    p.add_argument("--model", help="model id to call (required with --base-url)")
    args = p.parse_args()

    try:
        import openai
    except ImportError:
        print("the openai package is missing; see the docstring for a throwaway venv",
              file=sys.stderr)
        return 2
    print(f"openai {openai.__version__}", flush=True)

    if args.base_url:
        if not (args.token and args.model):
            p.error("--base-url needs --token and --model")
        ok = run(args.base_url, args.token, args.model, exact=None, models=None)
        return 0 if ok else 1
    if args.token or args.model:
        p.error("--token and --model go with --base-url")

    with SelfContained() as sc:
        ok = run(sc.base_url, sc.token, FAKE_MODEL, exact=FAKE_TEXT, models=FAKE_MODELS)
        if not ok:
            print("\n--- valet log ---\n" + sc.valet_log(), file=sys.stderr)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
