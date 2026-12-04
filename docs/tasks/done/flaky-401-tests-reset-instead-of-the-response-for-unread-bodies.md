---
id: "167007d3-8af7-49b4-a408-44bb3a800ab9"
number: 15
title: "Flaky 401 tests: reset instead of the response for unread bodies"
createdAt: "2026-12-04T19:23:59.450168Z"
updatedAt: "2026-12-04T19:46:44.841707Z"
assignees:
- "Claude Code"
categories:
- "standalone"
- "pipeline"
priority: "medium"
order: 7
---

## Overview

`tests/auth.rs` fails intermittently: a test that expects a 401 instead gets `Connection reset by peer` while reading the response. Find the cause and fix it in valet if real clients can hit it, not only in the test harness.

## Context

Not part of a milestone plan. Found 2026-12-04 while running the gates for #11 (M1 T3). It is not caused by T3: at commit `ca64ec7` (before T3), `cargo test --test auth` failed in 5 of 15 runs.

Failing tests seen over 20 runs: `other_schemes_and_malformed_values_are_401` (4), `tokens_and_hashes_never_reach_the_log` (2), `a_401_to_an_allowed_origin_carries_cors_headers`, `each_token_authenticates_as_its_own_client`, `the_hash_itself_is_not_a_token` (1 each). The panic is at `tests/common/mod.rs` in `TestValet::send`, `read_to_end`, with `ConnectionReset`.

Likely cause (not yet confirmed): every failing request is a `POST` with a body that valet refuses at the token check (`pipeline::auth`), before the body is read. The harness writes the head and the body in two writes and sends `Connection: close`. If valet answers and closes the socket while body bytes are still unread, or before they arrive, the kernel sends a TCP RST instead of a FIN, and the client can lose the 401 already in its receive buffer. A browser or SDK could then see a network error instead of a readable 401 (the PRD's M2 criterion that the browser can read the 401).

Decision needed, recommendation first:
1. **Recommended:** on refusals before the body is read (401, 403, 404, 421), let valet read and discard a small bounded amount of the request body (e.g. up to 64 KiB, for a short time) before closing, so the response is not lost to a reset. Larger bodies are still cut.
2. Fix only the harness (one write for head and body): hides the symptom; real clients can still hit it.

## Requirements

- Confirm the cause first (e.g. a test that sends the head, waits, then sends the body, and loops enough times to make the failure reliable).
- Fix in `src/pipeline.rs` or the serving setup in `src/main.rs`, as the decision says. The check order (S12) does not change: the body is discarded, never parsed or forwarded.
- Out of scope: rejections after the body was read (400, 413), which already read it.

## Acceptance Criteria

- [x] A test reproduces the reset reliably before the fix and passes after it.
- [x] `cargo test --test auth` passes 50 runs in a row.
- [x] The discarded body is never logged or forwarded.
- [x] Standard gates pass: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Examples

```sh
for i in $(seq 1 15); do cargo test -q --test auth 2>&1 | grep '^test result'; done | sort | uniq -c
```

## Implementation notes

- **Cause confirmed.** hyper drains only the body bytes already received (one poll) and then closes. Body bytes arriving later, or still unread, make the kernel answer with a TCP reset, and the client loses the response already in its receive buffer. `tests/unread_body.rs` sends the head, waits 50 ms, sends the body, waits 50 ms, then reads. Before the fix: **20 of 20 lost** (`Connection reset by peer`). After: 20 of 20 got their 401.
- **Decision: option 1**, recorded as D26 in `docs/architecture.md` § 5, and § 2 describes it. `src/drain.rs`: `drain_unread` is a layer inside `access_log` and around everything else. It wraps the body in `Tracked`, which marks it read on the first poll and passes `size_hint` through, so the 4 MiB early 413 still works. When nothing read the body, it reads and drops up to `DRAIN_LIMIT` (64 KiB) within `DRAIN_TIME` (1 s) before answering. A body whose `Content-Length` is over 64 KiB is not drained. Requests without a body (GET, preflights) are not wrapped.
- The harness `send` is unchanged in behaviour. `TestValet::try_send(req, Some(delay))` adds the slow-client mode and returns I/O errors instead of panicking.
- Tests: unit tests in `drain.rs` (a small body, stopping at the limit, skipping a declared-too-large body, the time limit with a paused clock; tokio `test-util` added as a dev feature). `tests/unread_body.rs`: a 1 KiB body, a body exactly at the limit, and the body never reaching upstream nor any trace log line for 401, 403, 404 and 421.
- `cargo test --test auth`: 50 of 50 runs passed. The full `cargo test` passed 10 runs in a row.