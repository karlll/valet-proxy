---
id: "368af427-71bf-4114-8093-b9f5643825f2"
number: 5
title: "M0: Answer CORS preflights"
createdAt: "2026-12-03T19:55:36.342160Z"
updatedAt: "2026-12-03T19:55:36.342160Z"
assignees: []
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

- [ ] `tests/preflight.rs`: the PRD's preflight (`authorization, content-type`) from `https://waos.computer` → 204 with exactly the headers above.
- [ ] Requested headers including all nine D8 `x-stainless-*` names → 204.
- [ ] Requested header `x-custom` → 403, no CORS headers; the captured log contains `x-custom`.
- [ ] Requested method `DELETE` → 403; unknown path → 403 (D6); origin not allowed → 403.
- [ ] With `Access-Control-Request-Private-Network: true` → 204 including `Access-Control-Allow-Private-Network: true`.
- [ ] Standard gates pass.