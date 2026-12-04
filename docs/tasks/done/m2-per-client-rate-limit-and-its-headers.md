---
id: "aede2853-b00b-48d1-a8a9-891978f436e8"
number: 20
title: "M2: Per-client rate limit and its headers"
createdAt: "2026-12-04T20:08:02.310188Z"
updatedAt: "2026-12-04T21:18:01.065099Z"
assignees:
- "Claude Code"
categories:
- "m2"
- "pipeline"
priority: "high"
order: 5
---

## Overview

Limit each client to `requests_per_minute` with a token bucket, and tell clients where
they stand on every response (F14, D9, D30).

## Context

Plan: docs/plans/m2.md, section T5. Depends on #16.
Builds on `pipeline::auth` (sets `ClientName`), `upstream::forward`, `AppState`, and `DEFAULT_EXPOSE_HEADERS` in `src/config.rs` (already lists `retry-after`, `x-ratelimit-remaining`, `x-ratelimit-reset`). Decisions F14, D9, D30; plan section "Rate limiter", choice 4.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/ratelimit.rs`: `Limiter` as in "Rate limiter", with unit tests that pass `now`.
- `src/lib.rs`: `AppState` holds the `Limiter`.
- `src/upstream.rs`: `take` at step 8 (choice 4); a 429 with `retry-after`.
- `src/pipeline.rs`: `auth` sets `x-ratelimit-remaining` and `x-ratelimit-reset` on every
  response for an authenticated client, unless `forward` already set them from `take`.
- `src/error.rs`: `rate_limited()` → 429 `requests` `rate_limit_exceeded`.
- Out of scope: persisting buckets across restarts; limits per origin.

## Acceptance Criteria

- [x] Unit tests: a full bucket of 60 allows 60 at once and refuses the 61st with `retry_after_s` = 1; after 30 s it holds 30; `reset_s` after 60 takes = 60; buckets of two clients are independent.
- [x] `tests/ratelimit.rs`: a client with `requests_per_minute = 5`: 5 requests → 200 with `x-ratelimit-remaining` 4…0; the 6th → 429 `rate_limit_exceeded` with `retry-after` ≥ 1, not sent upstream; another client is unaffected.
- [x] A request refused at step 6 or 7 takes no token (remaining unchanged) but carries the headers.
- [x] A browser page can read the headers: a 200 to an allowed origin has `Access-Control-Expose-Headers` naming them (default `[cors].expose_headers`).
- [x] Standard gates pass.

## Implementation notes

- `src/ratelimit.rs`: `Limiter` (`take`, `peek` → `Option<State>`), `State`, `Verdict`; 7 unit tests with injected `now`. Unknown client: `take` is `Limited`, `peek` is `None`. Unused buckets count as full (`reset` 0).
- `src/upstream.rs`: step 8 `take` after the body check (before the upstream call for `/v1/models`); 429 with `retry-after`, logged at `info`; `set_rate_headers` on every response after step 8; `X_RATELIMIT_REMAINING`, `X_RATELIMIT_RESET`.
- `src/pipeline.rs`: `auth` adds the headers from `peek` when `forward` did not set them, including on the step-6 403.
- `src/error.rs`: `rate_limited(retry_after_s)`. `src/lib.rs`: `AppState::limiter()`.
- `tests/ratelimit.rs`: 7 tests (5/min sequence and 429, other client unaffected, `/v1/models` takes a token, step-6 and step-7 refusals take none, 401 carries none, exposed to a page incl. the 429, SSE carries them). `tests/forward.rs`: upstream's `x-ratelimit-remaining: 0` is replaced by valet's.
- README (rate limits paragraph, 429 row), architecture § 2 step 8, § 3, § 4 updated.