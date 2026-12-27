---
id: "b0e9e59c-a651-4440-a80a-e77225a76aad"
number: 39
title: "M5: Checks, preflights and errors on /git paths"
createdAt: "2026-12-27T19:38:11.394389Z"
updatedAt: "2026-12-27T19:38:11.394389Z"
assignees: []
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

- [ ] `tests/git_checks.rs`: one test per 403, 404 and 429 row of "Errors" that needs no
      host, with status, `text/plain` and CORS headers.
- [ ] No git path ever gets a 401 from valet. A `Bearer` token is not accepted on `/git/`,
      nor `X-Valet-Token` on `/v1`.
- [ ] A browser client's token without an `Origin` is refused, and one from another origin.
- [ ] The preflight answer is the same for an allowed, a forbidden and an unlisted host.
- [ ] Using up the git bucket leaves the inference bucket full, and the reverse.
- [ ] Standard gates pass.