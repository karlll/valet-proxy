---
id: "5787c048-a109-4286-90d3-d1bd4c17bfbf"
number: 9
title: "M1: Forward POST /v1/responses through a shared forwarder"
createdAt: "2026-12-03T20:43:50.995745Z"
updatedAt: "2026-12-03T20:43:50.995745Z"
assignees: []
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

- [ ] `tests/responses.rs`: a non-streamed Responses call reaches the fake upstream at `POST /api/v1/responses` with the exact body and the real key; the response passes through.
- [ ] A streamed Responses call arrives chunk by chunk (as in `tests/forward.rs`).
- [ ] An upstream 400 with a body (stand-in for the `previous_response_id` refusal) reaches the client unchanged, with CORS headers for an allowed origin.
- [ ] A preflight for `POST /v1/responses` from an allowed origin gets 204; `tests/preflight.rs` still passes.
- [ ] All of `tests/forward.rs` still passes (chat unchanged).
- [ ] Standard gates pass.