---
id: "5787c048-a109-4286-90d3-d1bd4c17bfbf"
number: 9
title: "M1: Forward POST /v1/responses through a shared forwarder"
createdAt: "2026-12-03T20:43:50.995745Z"
updatedAt: "2026-12-04T19:11:16.326064Z"
assignees:
- "Claude Code"
categories:
- "m1"
- "upstream"
priority: "high"
order: 1
---

## Overview

Serve OpenAI's Responses API by forwarding it like chat completions, and turn the M0
forwarding code into one function that every endpoint uses.

## Context

Plan: docs/plans/m1.md, section T1. Depends on nothing.
Builds on M0: `src/upstream.rs` (`forward`, `chat_completions`, `MAX_BODY_BYTES`), `ROUTES` and `app()` in `src/lib.rs`, the fake upstream `spawn_upstream`/`Reply` in `tests/common/mod.rs`. Design: plan sections "Routes and endpoints" and choice 1. OpenRouter's Responses API is stateless (`previous_response_id` → 400 from OpenRouter).
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/upstream.rs`: `Endpoint`, `CHAT`, `RESPONSES` as in "Routes and endpoints"; `forward(state, &Endpoint, req)`; handlers `chat_completions` and `responses`.
- `src/lib.rs`: `ROUTES` gains `("/v1/responses", POST)`; the router maps it to `upstream::responses`.
- Body rules (4 MiB, JSON object) and header rules are the same as for chat.
- `tests/common/mod.rs`: the fake upstream also serves `POST /api/v1/responses` (same `Reply` kinds).
- Out of scope: any change to the request or response body; checking `previous_response_id` (OpenRouter's 400 passes through).

## Acceptance Criteria

- [x] `tests/responses.rs`: a non-streamed Responses call reaches the fake upstream at `POST /api/v1/responses` with the exact body and the real key; the response passes through.
- [x] A streamed Responses call arrives chunk by chunk (as in `tests/forward.rs`).
- [x] An upstream 400 with a body (stand-in for the `previous_response_id` refusal) reaches the client unchanged, with CORS headers for an allowed origin.
- [x] A preflight for `POST /v1/responses` from an allowed origin gets 204; `tests/preflight.rs` still passes.
- [x] All of `tests/forward.rs` still passes (chat unchanged).
- [x] Standard gates pass.

## Implementation notes

Done 2026-12-04. `src/upstream.rs`: `Endpoint { upstream_path, reads_body }`, `CHAT`, `RESPONSES`, public `forward(state, &Endpoint, req)`, which uses the route's own method and skips body reading and `Content-Type` when `reads_body` is false (ready for T2's `MODELS`). `ROUTES` and the router gained `/v1/responses`; the preflight picks it up from `ROUTES`. The fake upstream serves `/api/v1/responses` with the same `Reply` kinds. `tests/responses.rs` (7 tests): non-streamed exact body and real key, streamed chunk by chunk, upstream 400 passed through with CORS, body rules (400/413), 401 without token, GET is 404, preflight 204. All of `tests/forward.rs` and `tests/preflight.rs` unchanged and passing; all four gates pass. README status and architecture § 2 updated.