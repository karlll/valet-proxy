---
id: "56770027-14cc-44bf-8c6c-22baaf0fde41"
number: 7
title: "M0: Forward chat completions and stream the response"
createdAt: "2026-12-03T19:55:36.524217Z"
updatedAt: "2026-12-03T19:55:36.524217Z"
assignees: []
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

- [ ] `tests/forward.rs`: the fake upstream receives `POST /chat/completions` (under its base path) with `Authorization: Bearer <test key>` and the exact body bytes sent; **none** of the client's other headers (`cookie`, `origin`, `referer`, `x-stainless-lang`, `x-api-key`) arrive.
- [ ] A 5-chunk stream at 200 ms intervals reaches the test client as 5 separate reads, the first arriving before the second is sent (timestamps asserted).
- [ ] The client drops the response after the first chunk → the fake upstream observes the disconnect within 1 s.
- [ ] Upstream 429 with a JSON body → the client gets 429 and the same body, plus CORS headers when the origin is allowed.
- [ ] Upstream not listening → 502 `upstream_unreachable`.
- [ ] Body over 4 MiB → 413; body `[1,2]` or not JSON → 400.
- [ ] Standard gates pass.