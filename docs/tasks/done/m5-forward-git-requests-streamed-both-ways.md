---
id: "e0cb8c18-ac00-42d1-9175-79af213d9080"
number: 40
title: "M5: Forward git requests, streamed both ways"
createdAt: "2026-12-27T19:38:11.489837Z"
updatedAt: "2026-12-28T12:05:46.921317Z"
assignees:
- "Claude Code"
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

- [x] `tests/git_forward.rs`, with a fake host: exactly the listed headers arrive, and
      `X-Valet-Token`, `Origin`, `Cookie` and `Pragma` do not; the host's 401 comes back with
      `WWW-Authenticate`; a known length arrives as `Content-Length`.
- [x] Backpressure: with a client that stops reading a 256 MiB answer, the fake host has
      written less than 16 MiB after 2 s; the same for a 256 MiB request body and a host that
      stops reading.
- [x] The fake host sees the connection close within 1 s of the client leaving.
- [x] 502, 504, the idle cut in each direction, and `NotPublic` as 403, with short timeouts.
- [x] A body that takes longer to send than the header limit is not cut.
- [x] Standard gates pass.

## Implementation notes

- `src/git/relay.rs`: `forward(http, scheme, timeouts, r, method, headers, body)`. It gets no `Live`, so the key is out of reach (S15). `TO_HOST` holds the six headers D47 lists; `FROM_HOST` holds four (`Location` is #41's). `USER_AGENT_VALUE` is `git/2 (valet/<version>)`.
- The request body goes in `Sending`, an `http_body::Body` that passes the inner size hint on, so a `Content-Length` survives and others go chunked. It records `Progress`: when a piece last went on, and when the whole body was sent. reqwest's `Body::wrap` wants `Sync`, which axum's body is not, so it sits in an uncontended `Mutex`.
- The limits are a watchdog `select!` beside `send()`, not a timer inside the body: when the host stops reading, hyper stops polling the body, and a timer inside it would never fire. No progress for `stream_idle` while sending is 504; once the body is sent, `headers` counts (plan choice 4) and is 504 too. The response streams through `upstream::idle_limited`, now `pub(crate)`.
- Errors: `NotPublic` in the error chain is 403 `<host> has no public address`; any other send failure is 502 `cannot reach <host>`. A 3xx other than 304 is 502 `… answered with a redirect, which valet does not follow` until #41.
- `AppState` holds `git_http` and `git_scheme` (`relay::Scheme`, `Https` in production). `AppState::with_git_test_client` (`#[doc(hidden)]`) switches to `http:` for tests. `tests/common`: `spawn_valet_git`. Every other test valet gets a git client whose lookup always fails, so no test reaches github.com.
- Tests: `tests/git_forward.rs` (14) with an axum fake host at `git.test:<port>`: header lists both ways, chunked vs `Content-Length`, the host's 401, backpressure both ways at 256 MiB, the close seen within 1 s in both phases, 502, 403 `NotPublic`, 504, the idle cut each way, a body slower than the header limit, and a redirect. Mutation-checked: the header clock started at the request, the send idle check off, and a buffered request body each make their test fail.
- Docs: architecture § 2b, step 9. CHANGELOG: the git relay, since `[git]` now does something.