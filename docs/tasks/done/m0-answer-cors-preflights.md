---
id: "368af427-71bf-4114-8093-b9f5643825f2"
number: 5
title: "M0: Answer CORS preflights"
createdAt: "2026-12-03T19:55:36.342160Z"
updatedAt: "2026-12-03T20:08:56.988197Z"
assignees:
- "Claude Code"
categories:
- "m0"
- "cors"
priority: "high"
order: 4
---

## Overview

Answer `OPTIONS` preflights from allowed origins without a token (pipeline step 3), and
refuse the rest with 403 and a log line, since a refused preflight is otherwise
invisible to the client.

## Context

Plan: docs/plans/m0.md, section T4. Depends on #4.
Builds on src/cors.rs and src/pipeline.rs (T3). Behaviour from docs/PRD.md "Browser clients and CORS"; decisions D6 and D8 (header list); plan choice 5 (refuse unlisted headers).
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/cors.rs`: preflight handler, after the Host and Origin checks and before routing.
- Allowed when: the path is a known route; `Access-Control-Request-Method` equals that route's method; every name in `Access-Control-Request-Headers` (comma-separated, trimmed, case-insensitive) is in `allow_headers`.
- Allowed → 204 with `Access-Control-Allow-Origin` (echoed), `Access-Control-Allow-Methods: GET, POST`, `Access-Control-Allow-Headers: <configured list>`, `Access-Control-Max-Age: <max_age_seconds>`, `Vary: Origin`; plus `Access-Control-Allow-Private-Network: true` when the request has `Access-Control-Request-Private-Network: true`.
- Refused → 403, no CORS headers, empty body; `info` log with origin, path, requested method, requested headers, and the reason (which header, which method).
- `OPTIONS` without `Origin` → 403 (not a preflight).
- Never reads a token or body; never calls upstream.

## Acceptance Criteria

- [x] `tests/preflight.rs`: the PRD's preflight (`authorization, content-type`) from `https://waos.computer` → 204 with exactly the headers above.
- [x] Requested headers including all nine D8 `x-stainless-*` names → 204.
- [x] Requested header `x-custom` → 403, no CORS headers; the captured log contains `x-custom`.
- [x] Requested method `DELETE` → 403; unknown path → 403 (D6); origin not allowed → 403.
- [x] With `Access-Control-Request-Private-Network: true` → 204 including `Access-Control-Allow-Private-Network: true`.
- [x] Standard gates pass.

## Implementation notes

Done 2026-12-03.
- `src/cors.rs`: `preflight()` builds the 204 or the bare 403; `check_preflight()` returns a `PreflightRefusal` (`NoOrigin`, `NoRequestMethod`, `UnknownPath`, `MethodNotAllowed`, `HeaderNotAllowed`), logged at `info` with origin, path, requested method and headers.
- `src/pipeline.rs::front`: step 3. `OPTIONS` is answered right after the Host and Origin checks, before routing and before any token check. A disallowed origin is refused by step 2 (also a 403 with no CORS headers).
- `src/lib.rs`: `pub const ROUTES` is the one route table; the router is built from it and the preflight check reads it, so a preflight is allowed exactly for what a real request may do.
- `Access-Control-Allow-Methods` is `GET, POST` as the PRD specifies, though M0 routes only POST; the method check itself uses `ROUTES`.
- Test harness: `capture_logs()` in `tests/common/mod.rs`. The first version (a per-test `set_default` subscriber) was flaky when tests ran in parallel, because `tracing` caches callsite interest across threads. Now one global subscriber per test binary writes into per-thread buffers, and log tests use `#[tokio::test(flavor = "current_thread")]`. 5 consecutive runs stable.
- Tests: 14 in `tests/preflight.rs`.