---
id: "3b47d7cb-0d2f-4f33-b2eb-32f34db018e8"
number: 4
title: "M0: Server, Host and Origin checks, errors and CORS headers"
createdAt: "2026-12-03T19:55:36.250725Z"
updatedAt: "2026-12-03T19:55:36.250725Z"
assignees: []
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

- [ ] `tests/host_origin.rs`: `Host: evil.example` → 421, body names the configured host, no `Access-Control-*` headers.
- [ ] Same file: `Origin: https://evil.example` → 403 `origin_not_allowed`, no `Access-Control-*` headers.
- [ ] Same file: `Origin: https://waos.computer` on an unknown path → 404 **with** `Access-Control-Allow-Origin: https://waos.computer`, `Vary: Origin`, `Access-Control-Expose-Headers`.
- [ ] Same file: no `Origin` → 404 with no `Access-Control-*` headers.
- [ ] Check order: a request with both a bad Host and a bad Origin gets 421.
- [ ] Standard gates pass.