---
id: "3b47d7cb-0d2f-4f33-b2eb-32f34db018e8"
number: 4
title: "M0: Server, Host and Origin checks, errors and CORS headers"
createdAt: "2026-12-03T19:55:36.250725Z"
updatedAt: "2026-12-03T20:06:37.232030Z"
assignees:
- "Claude Code"
categories:
- "m0"
- "pipeline"
priority: "high"
order: 3
---

## Overview

Serve HTTP on the configured listener, with steps 1, 2 and 4 of the pipeline, the D21
error type and CORS headers on every response to an allowed origin. Also build the
integration-test harness the later tasks use.

## Context

Plan: docs/plans/m0.md, section T3. Depends on #2.
Builds on src/config.rs (T1). Design: plan sections "Pipeline", "Logging" and the error table; check order in docs/architecture.md § 2; decisions D11 and D21.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/error.rs`: `ApiError { status, kind, code, message }` → `IntoResponse` with the D21 body; the table under "Pipeline" above.
- `src/pipeline.rs`: middleware in order — Host check (421, D11 message naming `hosts[0]`, no CORS); Origin check (absent passes; not in `cors.origins` → 403, no CORS, `info` log with origin, method, path).
- `src/cors.rs`: a layer that adds `Access-Control-Allow-Origin` (the request's origin, echoed), `Vary: Origin` and `Access-Control-Expose-Headers` to **every** response when the request's Origin was allowed, including 4xx/5xx.
- `src/lib.rs`: `app(state) -> Router` with `POST /v1/chat/completions` (a stub returning 501 until T6) and a fallback that returns 404 `not_found`.
- `src/main.rs`: bind `listen[0].address`, serve `app`; request log line as in "Logging".
- `tests/common/mod.rs`: `spawn_valet(config) -> (base_url, handle)` on an ephemeral port (the test config's `hosts` is set to match), and a `ConfigBuilder`.
- Out of scope: preflight (T4), token (T5).

## Acceptance Criteria

- [x] `tests/host_origin.rs`: `Host: evil.example` → 421, body names the configured host, no `Access-Control-*` headers.
- [x] Same file: `Origin: https://evil.example` → 403 `origin_not_allowed`, no `Access-Control-*` headers.
- [x] Same file: `Origin: https://waos.computer` on an unknown path → 404 **with** `Access-Control-Allow-Origin: https://waos.computer`, `Vary: Origin`, `Access-Control-Expose-Headers`.
- [x] Same file: no `Origin` → 404 with no `Access-Control-*` headers.
- [x] Check order: a request with both a bad Host and a bad Origin gets 421.
- [x] Standard gates pass.

## Implementation notes

Done 2026-12-03.
- `src/pipeline.rs::front`: one middleware with the checks in S12 order (Host → Origin → [preflight goes here in T4] → router); it adds the CORS headers to whatever response comes back, so errors get them too. `access_log` is the outermost layer: one line per request.
- Host: the `Host` header, or the URI authority for HTTP/2; compared lowercased against `listen[0].hosts`. The 421 names `hosts[0]`.
- Origin: exact string match against `cors.origins`; a non-text `Origin` and `null` are refused.
- `src/error.rs`: `ApiError` with D21 constructors so far: `misdirected_host`, `origin_not_allowed`, `not_found`, `not_implemented` (the 501 stub until T6).
- `src/lib.rs`: `AppState(Arc<{config, key}>)`, `app(state)`. Deviation: `method_not_allowed_fallback` → 404, so a GET on a POST route gets the same D21 404 as an unknown path (S5), not a bare 405.
- `src/main.rs`: tokio runtime, binds `listen[0]`, graceful shutdown on Ctrl-C or SIGTERM; `tracing-subscriber` with `RUST_LOG` (default `info`), with ANSI colors only when stderr is a terminal (so launchd/systemd logs stay plain).
- `tests/common/mod.rs`: `ConfigBuilder` (renders TOML, so tests go through real parse + validate), `spawn_valet()` on `127.0.0.1:0`, and a raw HTTP/1.1 client (`Req`/`Resp`) so tests control every header, `Host` included. `key::load_with_env` became `pub` for it.
- Tests: 11 in `tests/host_origin.rs`. Also smoke-tested the binary with curl: 404, 421 for `localhost`, CORS headers on the 404 to an allowed origin, clean SIGTERM shutdown.