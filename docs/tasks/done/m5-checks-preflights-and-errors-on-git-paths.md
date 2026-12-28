---
id: "b0e9e59c-a651-4440-a80a-e77225a76aad"
number: 39
title: "M5: Checks, preflights and errors on /git paths"
createdAt: "2026-12-27T19:38:11.394389Z"
updatedAt: "2026-12-28T11:52:23.298265Z"
assignees:
- "Claude Code"
categories:
- "m5"
- "pipeline"
priority: "high"
order: 4
---

## Overview

Everything that can refuse a git request before a host is contacted, in § 2b's order.

## Context

Plan: docs/plans/m5.md, section T4 and the design parts “Errors”, “The request”, plan choices 1, 6 and 7, and architecture § 2b. Depends on: #36 (T1), #37 (T2).
`pipeline::front` (`src/pipeline.rs`) does Host, Origin and preflight; `auth` is a route layer for the `ROUTES` in `src/lib.rs` and its private `authenticate` compares tokens in constant time; `cors::preflight` and `cors::decorate` (`src/cors.rs`) read `[cors]`'s lists; `drain::drain_unread` wraps everything. `ApiError` (`src/error.rs`) is JSON and stays for `/v1`.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/pipeline.rs`: `front` handles `/git/` with its own CORS lists and text errors (plan
  choice 6); `access_log` gains `git` (plan choice 7).
- `src/cors.rs`: preflight for git paths, by shape only (S5).
- `src/git/mod.rs`: `handle` with steps 4–8; share the constant-time token comparison with
  `auth`. A request that passes them gets a 502 until T5.
- `src/git/error.rs`.
- A refused `POST` is drained as in D26.

## Acceptance Criteria

- [x] `tests/git_checks.rs`: one test per 403, 404 and 429 row of "Errors" that needs no
      host, with status, `text/plain` and CORS headers.
- [x] No git path ever gets a 401 from valet. A `Bearer` token is not accepted on `/git/`,
      nor `X-Valet-Token` on `/v1`.
- [x] A browser client's token without an `Origin` is refused, and one from another origin.
- [x] The preflight answer is the same for an allowed, a forbidden and an unlisted host.
- [x] Using up the git bucket leaves the inference bucket full, and the reverse.
- [x] Standard gates pass.

## Implementation notes

- `src/pipeline.rs`: `front` checks `git::is_git_path` once. On `/git/` the 421 and the `Origin` 403 are `GitError` text, preflights go to `cors::git_preflight`, and every other request goes to `git::handle`, never the router or `auth`, so no git path can get a 401. `access_log` has the `git` field from the `GitAccess` response extension.
- `src/git/mod.rs`: `handle(state, live, req, host)` runs steps 4–8 and sets `GitAccess` (`read`/`push`) and `ClientName` on its responses. `X_VALET_TOKEN` is the header. Until #40, a request that passes gets 502 `cannot reach <host>: forwarding git requests is not built yet` (`GitError::not_forwarded`, for #40 to replace).
- `src/token.rs`: `find_client(token, config)` is the constant-time lookup, now shared by `pipeline::authenticate` (Bearer) and `git::handle` (X-Valet-Token).
- `src/lib.rs`: `Live` holds each client's `git::Rights` beside its `Policy`, rebuilt on reload; `Live::rights(name)`.
- `src/cors.rs`: `git_preflight` checks by shape: `[git]` present, then `git::request::parse` with `Access-Control-Request-Method`, plus `GIT_ALLOW_HEADERS` (the six headers sent to the host, plus `pragma` and `x-valet-token`). `decorate_git` exposes `www-authenticate, retry-after`. The `/v1` and git preflights share `answer`, `origin_and_method` and `check_requested_headers`; there is a new `PreflightRefusal::NotGit`.
- `src/git/error.rs`: `GitError` with one constructor per row of "Errors", plus `misdirected_host` and `origin_not_allowed`. The body is `valet: <reason>\n`, as `text/plain; charset=utf-8`; `retry-after` on 429. No `x-ratelimit-*` on git responses.
- D26 needed no change: `drain::drain_unread` already wraps `front`. `a_refused_push_survives_a_late_body` was checked to fail with resets when the drain layer is removed.
- Tests: `tests/git_checks.rs` (15), `access_log::git_requests_log_read_or_push`, and a unit test in `git::error`.
- Docs: the README log paragraph, architecture § 2a (log fields), § 2b ("In the code"), and D31's field list (plan choice 7). CHANGELOG: the `git` log field, which is visible on every line already.