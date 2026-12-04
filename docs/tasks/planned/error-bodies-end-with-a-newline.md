---
id: "5621fb9b-350b-4737-8b83-dca90971466b"
number: 23
title: "Error bodies end with a newline"
createdAt: "2026-12-04T21:57:08.359428Z"
updatedAt: "2026-12-04T21:57:08.359428Z"
assignees: []
categories:
- "standalone"
- "pipeline"
priority: "low"
order: 1
---

## Overview

Valet's own error bodies end without a newline (the JSON stops at `}`). At a shell prompt the body then looks missing: the next prompt is drawn over the unterminated line, so a readable 403 appears empty. End them with `\n`.

## Context

Not part of a milestone plan. Found 2026-12-04 during M2's exit demo (docs/plans/m2.md, Log): `fetch` in a waos terminal with a local client's token printed nothing and exited 0. `fetch -i … ; echo` showed `HTTP 403` and the full `origin_not_allowed` body, and `| wc -c` counted all 126 bytes. Valet and waos were both correct; only the missing newline hid the output. `curl` without `-i` shows the same effect (the prompt starts on the body's line).

Every error body valet writes itself comes from one place: `impl IntoResponse for ApiError` in `src/error.rs` (`json!` + `axum::Json`), format per D21 in `docs/architecture.md`. JSON parsers ignore trailing whitespace, so clients that parse the body are unaffected; `Content-Length` follows the body. Karl agreed to the change on 2026-12-04.

## Requirements

- `src/error.rs`, `ApiError::into_response`: serialize the body with `serde_json::to_vec`, push `b'\n'`, and respond with `Content-Type: application/json` and the status as now. The JSON content (D21) does not change.
- A unit test in `src/error.rs` (or an integration test) that the raw body of an `ApiError` ends in `}\n` and still parses as JSON.
- Out of scope:
  - Bodies passed through from OpenRouter: streamed untouched (hard constraint), never altered.
  - The filtered `/v1/models` body (D32): a rewritten upstream response, not a valet error.
  - Refused preflights: a bare 403 with no body (D6).

## Acceptance Criteria

- [ ] A test: the raw bodies of a 401 `invalid_api_key`, a 403 `origin_not_allowed` and a 429 `rate_limit_exceeded` end in `}\n`, have a `Content-Length` equal to their length, and parse as JSON with the same `error` object as before.
- [ ] Existing tests pass unchanged (they parse the JSON; none should need edits beyond exact-byte comparisons, if any).
- [ ] `tests/no_key_leak.rs` passes.
- [ ] Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Examples

Before:

```text
$ curl -s http://127.0.0.1:8080/v1/models
{"error":{"message":"…","type":"authentication_error","code":"invalid_api_key"}}$ 
```

After:

```text
$ curl -s http://127.0.0.1:8080/v1/models
{"error":{"message":"…","type":"authentication_error","code":"invalid_api_key"}}
$ 
```