---
id: "e89eb7bb-2542-4bf9-89bb-a289457aefc9"
number: 11
title: "M1: Upstream timeouts: 502, 504 and the stream idle limit"
createdAt: "2026-12-03T20:43:51.174625Z"
updatedAt: "2026-12-03T20:43:51.174625Z"
assignees: []
categories:
- "m1"
- "upstream"
priority: "high"
order: 3
---

## Overview

Bound how long valet waits on OpenRouter (D24, F8). A slow connect is a 502; slow
response headers are a 504; a stream that goes silent for 120 s is cut.

## Context

Plan: docs/plans/m1.md, section T3. Depends on #10.
Builds on `forward` and `upstream::client()` (T1/T2) and `AppState` in `src/lib.rs`. Decision D24; plan section "Timeouts (D24)" and choices 3–4. Error type in `src/error.rs` (D21).
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/upstream.rs`: `Timeouts` with D24's defaults; `client(&Timeouts)` sets `connect_timeout`; `forward` wraps `send()` in `tokio::time::timeout(headers)`, and wraps the body stream with the idle limit (yields `io::ErrorKind::TimedOut` and logs `warn`).
- `src/lib.rs`: `AppState` holds the `Timeouts`; `AppState::with_timeouts(self, Timeouts)` for tests.
- `src/error.rs`: `upstream_timeout()` → 504, `api_error`, `upstream_timeout`.
- `futures-util` moves from dev-dependency to dependency if the stream wrapper uses it.
- `tests/common/mod.rs`: `Reply::Delay(Duration)` (headers only after a delay) and `Reply::SseStall { n, stall }` (n chunks, then silence).

## Acceptance Criteria

- [ ] `tests/timeouts.rs`: headers timeout 200 ms and an upstream delaying 1 s → 504 `upstream_timeout` in OpenAI format, within 500 ms; with CORS headers for an allowed origin.
- [ ] Idle limit 200 ms and an upstream that sends 2 chunks and stalls → the client gets the 2 chunks, then the connection ends before 1 s; the fake upstream sees its stream dropped; a `warn` line names the cut.
- [ ] A stream with chunks every 100 ms and idle limit 200 ms runs to `[DONE]` (activity resets the limit).
- [ ] Unreachable upstream still → 502 `upstream_unreachable`.
- [ ] `AppState::new` uses 10 s / 600 s / 120 s (unit test on `Timeouts::default()`).
- [ ] Standard gates pass.