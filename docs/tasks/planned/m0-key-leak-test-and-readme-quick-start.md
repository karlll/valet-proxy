---
id: "3b111e9b-5de9-4fc6-ada9-e2c75d90cd66"
number: 8
title: "M0: Key-leak test and README quick start"
createdAt: "2026-12-03T19:55:36.615527Z"
updatedAt: "2026-12-03T19:55:36.615527Z"
assignees: []
categories:
- "m0"
- "docs"
priority: "medium"
order: 7
---

## Overview

Prove the M0 exit criterion that the key appears in no response, header or log line,
and write the reader documentation someone needs to run valet from waos.

## Context

Plan: docs/plans/m0.md, section T7. Depends on #5, #7.
Builds on everything in M0 (T1–T6). Spike S1 (docs/spikes/s1-worker-loopback.md) found the permission behaviour the README must describe.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `tests/no_key_leak.rs`: with a distinctive test key, run every scenario from T3–T6 (421, 403, preflight allowed and refused, 401, 404, 400, 413, 502, upstream 4xx, stream, aborted stream) with logs captured at `trace`; assert the key's bytes appear in no status line, header, body or log line. The fake upstream is the only place it may appear.
- `README.md`: what valet is (one paragraph); build (`cargo build --release`); a minimal config; making a token by hand (T5's example); running; calling it from waos with `/bin/fetch`; the Loopback network permission (grant it before starting an agent; a pending or blocked permission looks like a dead proxy); revoking it; "not yet" list pointing at `docs/PLAN.md`.
- `docs/architecture.md`: drop *(planned)* from the parts M0 built; *Covers* line → M0.

## Acceptance Criteria

- [ ] `tests/no_key_leak.rs` passes, and fails when a deliberate leak is introduced (e.g. temporarily echoing the outgoing `Authorization` header; checked once by hand while writing the test, noted in the card).
- [ ] Following `README.md` from a clean checkout reaches a working `/bin/fetch` call (verified in the exit demo).
- [ ] Standard gates pass.