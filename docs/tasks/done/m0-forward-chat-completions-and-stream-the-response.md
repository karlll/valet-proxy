---
id: "56770027-14cc-44bf-8c6c-22baaf0fde41"
number: 7
title: "M0: Forward chat completions and stream the response"
createdAt: "2026-12-03T19:55:36.524217Z"
updatedAt: "2026-12-03T20:13:31.209605Z"
assignees:
- "Claude Code"
categories:
- "m0"
- "upstream"
priority: "high"
order: 6
---

## Overview

Replace the stub: read and check the body, send it to OpenRouter with the real key, and
stream the response back untouched, cancelling upstream when the client leaves (F2, F5,
F6, F7, D4).

## Context

Plan: docs/plans/m0.md, section T6. Depends on #3, #6.
Builds on src/key.rs (T2), the auth step (T5) and the stub route in src/lib.rs (T3). Design: plan section "Outgoing request"; decisions D4, D20 (fake upstream); header rules in docs/architecture.md § 3.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/upstream.rs`: one shared `reqwest::Client` (rustls); `forward(state, client_req) -> Response` as in "Outgoing request".
- Body: `axum::body::to_bytes(body, MAX_BODY_BYTES)` (413 when over); `serde_json::from_slice::<serde_json::Map<…>>` (400 `invalid_json` when not a JSON object); forward the original bytes.
- Errors before an upstream response → 502 `upstream_unreachable`; the message never includes the URL's credentials or any header.
- `tests/common/mod.rs`: the fake upstream (D20). It records each request's method, path and headers; serves a non-streamed JSON reply, a timed SSE stream (N chunks, an interval), or a given error status; and reports when a stream's client disconnects.

## Acceptance Criteria

- [x] `tests/forward.rs`: the fake upstream receives `POST /chat/completions` (under its base path) with `Authorization: Bearer <test key>` and the exact body bytes sent; **none** of the client's other headers (`cookie`, `origin`, `referer`, `x-stainless-lang`, `x-api-key`) arrive.
- [x] A 5-chunk stream at 200 ms intervals reaches the test client as 5 separate reads, the first arriving before the second is sent (timestamps asserted).
- [x] The client drops the response after the first chunk → the fake upstream observes the disconnect within 1 s.
- [x] Upstream 429 with a JSON body → the client gets 429 and the same body, plus CORS headers when the origin is allowed.
- [x] Upstream not listening → 502 `upstream_unreachable`.
- [x] Body over 4 MiB → 413; body `[1,2]` or not JSON → 400.
- [x] Standard gates pass.

## Implementation notes

Done 2026-12-03.
- `src/upstream.rs`: `chat_completions` → `forward(state, "chat/completions", req)`. The body is read with `axum::body::to_bytes(…, MAX_BODY_BYTES)`; going over the limit is recognised via `http_body_util::LengthLimitError` in the error chain → 413. Not a JSON object → 400 `invalid_json`. Original bytes are forwarded.
- Outgoing: `Authorization` (key, sensitive) and `Content-Type` only; reqwest adds `host`, `content-length` and `accept`. Response: status, `Content-Type`, and `bytes_stream()` as the body.
- `upstream::client()` (one per `AppState`): no redirects, `no_proxy()` (so `HTTP(S)_PROXY` from the environment cannot receive requests carrying the key), no compression features (bytes pass through as sent).
- Deviation: a body that cannot be read (broken framing, client gone) gets 400 `invalid_body`, a code not in the plan's table, rather than being reported as `invalid_json`.
- Errors added to `src/error.rs`: `invalid_json`, `unreadable_body`, `body_too_large`, `upstream_unreachable`; the 501 stub is removed.
- Test harness: `spawn_upstream(Reply)` is the fake OpenRouter (D20). It records requests, serves JSON or timed SSE, and marks a disconnect when its stream is dropped early. `ConfigBuilder`'s default `base_url` is now `http://127.0.0.1:9/api/v1` (closed), so tests that pass auth get a quick 502 and no test ever reaches OpenRouter.
- Disconnect: the client drops after the first chunk; the fake upstream sees its stream dropped well within 1 s.
- Checked early for T7: at `trace` level, a forwarded request logs 15 lines, none containing the key or "authorization".
- Tests: 10 in `tests/forward.rs` (5 runs stable); `tests/auth.rs` and `tests/host_origin.rs` now expect 502 where they expected the 501 stub.