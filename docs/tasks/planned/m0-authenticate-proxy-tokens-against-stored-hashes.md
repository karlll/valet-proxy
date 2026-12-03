---
id: "253194b6-710e-4aca-a74b-51530536c694"
number: 6
title: "M0: Authenticate proxy tokens against stored hashes"
createdAt: "2026-12-03T19:55:36.433380Z"
updatedAt: "2026-12-03T19:55:36.433380Z"
assignees: []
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

- [ ] `tests/auth.rs`: valid token → reaches the handler (501 stub until T6); wrong token → 401 D21 body; missing header → 401; `Basic …` → 401.
- [ ] A 401 to `Origin: https://waos.computer` carries `Access-Control-Allow-Origin` (PRD M2 criterion, brought forward).
- [ ] Two clients configured: each token authenticates as its own client name (asserted via the log).
- [ ] Standard gates pass.

## Examples

```sh
TOKEN=$(openssl rand -base64 32 | tr -d '=+/' )
printf %s "$TOKEN" | shasum -a 256 | cut -d' ' -f1   # → token_sha256
```