---
id: "e0cb8c18-ac00-42d1-9175-79af213d9080"
number: 40
title: "M5: Forward git requests, streamed both ways"
createdAt: "2026-12-27T19:38:11.489837Z"
updatedAt: "2026-12-27T19:38:11.489837Z"
assignees: []
categories:
- "m5"
- "upstream"
priority: "high"
order: 5
---

## Overview

Pass a checked request to its host and the answer back, holding neither in memory (F24, D47).

## Context

Plan: docs/plans/m5.md, section T5 and the design parts “The relay”, plan choices 4 and 5. Depends on: #38 (T3), #39 (T4).
`upstream::idle_limited` (`src/upstream.rs`) cuts a stream after a silence, and `Timeouts` holds D24's limits. `reqwest::Body::wrap` takes an `http_body::Body` and keeps its size hint. Tests start valet with `spawn_valet_timeouts` (`tests/common/mod.rs`); its `FakeUpstream` is OpenRouter's stand-in, git needs its own.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/git/relay.rs`: `forward`, with the header lists in "Design", plan choices 4 and 5,
  and D24's limits. It does not take `Live`, only what it needs, so the OpenRouter key is
  not in its reach (S15).
- The client going away ends the upstream request, also while it is sending.
- Out of scope: redirects (a 502 until T6).

## Acceptance Criteria

- [ ] `tests/git_forward.rs`, with a fake host: exactly the listed headers arrive, and
      `X-Valet-Token`, `Origin`, `Cookie` and `Pragma` do not; the host's 401 comes back with
      `WWW-Authenticate`; a known length arrives as `Content-Length`.
- [ ] Backpressure: with a client that stops reading a 256 MiB answer, the fake host has
      written less than 16 MiB after 2 s; the same for a 256 MiB request body and a host that
      stops reading.
- [ ] The fake host sees the connection close within 1 s of the client leaving.
- [ ] 502, 504, the idle cut in each direction, and `NotPublic` as 403, with short timeouts.
- [ ] A body that takes longer to send than the header limit is not cut.
- [ ] Standard gates pass.