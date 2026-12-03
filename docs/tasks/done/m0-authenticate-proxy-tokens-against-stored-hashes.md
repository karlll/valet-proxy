---
id: "253194b6-710e-4aca-a74b-51530536c694"
number: 6
title: "M0: Authenticate proxy tokens against stored hashes"
createdAt: "2026-12-03T19:55:36.433380Z"
updatedAt: "2026-12-03T20:10:48.400464Z"
assignees:
- "Claude Code"
categories:
- "m0"
- "pipeline"
priority: "high"
order: 5
---

## Overview

Require `Authorization: Bearer <token>` on every non-preflight request to a known route,
matched by SHA-256 against the configured clients in constant time (F4, S2).

## Context

Plan: docs/plans/m0.md, section T5. Depends on #4.
Builds on src/pipeline.rs and the test harness in tests/common/mod.rs (T3). Requirements F4 and S2 in docs/PRD.md.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/pipeline.rs`: auth step after routing. Parse `Bearer <token>` (case-insensitive scheme); hash with `sha2::Sha256`; compare against **every** client's hash with `subtle::ConstantTimeEq`, without an early exit; attach the matched client's name to the request extensions for logging.
- Missing, malformed or unknown → 401 `invalid_api_key`, with CORS headers when the origin is allowed.
- The log line carries the client name, never the token or its hash.

## Acceptance Criteria

- [x] `tests/auth.rs`: valid token → reaches the handler (501 stub until T6); wrong token → 401 D21 body; missing header → 401; `Basic …` → 401.
- [x] A 401 to `Origin: https://waos.computer` carries `Access-Control-Allow-Origin` (PRD M2 criterion, brought forward).
- [x] Two clients configured: each token authenticates as its own client name (asserted via the log).
- [x] Standard gates pass.

## Examples

```sh
TOKEN=$(openssl rand -base64 32 | tr -d '=+/' )
printf %s "$TOKEN" | shasum -a 256 | cut -d' ' -f1   # → token_sha256
```

## Implementation notes

Done 2026-12-03.
- `src/pipeline.rs`: `auth` middleware and `authenticate()`. The token is SHA-256 hashed, hex-encoded, and compared with `subtle::ConstantTimeEq` against every client's `token_sha256`, without stopping at a match. Accepts `Bearer` in any case; an empty token, another scheme or a bare token is 401.
- It is a `route_layer` in `src/lib.rs`, so it runs only on matched routes: unknown paths and wrong methods get 404 first (S12 order), with no token needed.
- `ClientName` is set on the request extensions (for handlers, T6) and the response extensions (the access log prints `client=<name>`, or `-`).
- `ApiError::invalid_api_key()`: 401, `authentication_error`, `invalid_api_key`.
- Beyond the card: `tests/auth.rs::tokens_and_hashes_never_reach_the_log` checks that neither the token, a wrong token nor the stored hash appear in the log.
- Tests: 11 in `tests/auth.rs`; `tests/host_origin.rs`'s stub test now sends the token.