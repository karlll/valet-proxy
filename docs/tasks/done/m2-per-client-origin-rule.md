---
id: "d77793cf-1147-427b-b3e4-a762c9937be1"
number: 17
title: "M2: Per-client origin rule"
createdAt: "2026-12-04T20:08:02.036586Z"
updatedAt: "2026-12-04T20:14:29.762882Z"
assignees:
- "Claude Code"
categories:
- "m2"
- "pipeline"
priority: "high"
order: 2
---

## Overview

A token for a browser client is accepted only with one of its origins; a token for a
local program only without an `Origin` (F15, step 6).

## Context

Plan: docs/plans/m2.md, section T2. Depends on #16.
Builds on `pipeline::auth` and `ClientName` in `src/pipeline.rs`, `cors::decorate` (applied by `pipeline::front` to every response for an allowed origin), `ApiError` in `src/error.rs`. Decisions F15, D7, D34; plan choice 3. Existing tests in `tests/` send `Origin` with the single test client; they need a second, browser test client in `tests/common/mod.rs`.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/pipeline.rs`: in `auth`, after the token matched: with `origins` empty, any
  `Origin` → 403; otherwise the request's `Origin` must be one of the client's origins.
  Logged at `info` ("refused: origin not allowed for client", client, origin).
- `src/error.rs`: `client_origin_not_allowed()` → 403 `permission_error` `origin_not_allowed`.
- The 403 carries CORS headers (plan choice 3); a preflight is unchanged (no token).
- Out of scope: preflights per client (they carry no token).

## Acceptance Criteria

- [x] `tests/client_origin.rs`: a client with `origins = ["https://waos.computer"]` — with that origin → reaches upstream; with no `Origin` → 403 `origin_not_allowed`; with `http://localhost:5173` (in `[cors].origins`, not the client's) → 403, with CORS headers for that origin.
- [x] A client with `origins = []`: no `Origin` → upstream; `Origin: https://waos.computer` → 403 with CORS headers.
- [x] Nothing reaches the fake upstream for any refusal.
- [x] Existing tests that send an `Origin` use a client that lists it.
- [x] Standard gates pass.

## Implementation notes

- `src/pipeline.rs`: `authenticate` now returns the matching `&Client`. `auth` checks the origin rule right after the token (step 6): no `Origin` passes only for a client with `origins = []`; an `Origin` must be one of the client's. A refusal logs at `info` ("refused: origin not allowed for client", `client`, `origin`) and carries `ClientName`, so the access log names the client too.
- `src/error.rs`: `ApiError::client_origin_not_allowed()` → 403 `permission_error` `origin_not_allowed`, message "this proxy token is not allowed from this origin".
- CORS on the 403 needed no code: `front` already decorates every response to an allowed origin (plan choice 3). A preflight never reaches `auth`, so it is unchanged.
- `tests/common/mod.rs`: a second, always-present `[[client]]` "browser" (`BROWSER_TOKEN`, `BROWSER_TOKEN_SHA256`) with origins waos and dev; `ConfigBuilder.browser_client` sets its lines. Tests in `forward`, `models`, `responses`, `no_key_leak` and `timeouts` that send an `Origin` with a valid token now use it.
- `tests/client_origin.rs` (9 tests): the card's cases, plus `/v1/models` under the rule, preflight unchanged, a wrong token still 401 before 403, and the log line.
- README: a troubleshooting row for the new 403.