---
id: "2691deac-b19c-4d54-bf2b-e72ed053e8be"
number: 34
title: "OpenAPI spec for valet's endpoints and errors"
createdAt: "2026-12-05T21:13:23.639966Z"
updatedAt: "2026-12-05T21:16:34.955907Z"
assignees:
- "Claude Code"
categories:
- "standalone"
- "docs"
priority: "medium"
order: 1
---

## Overview

Clients that want generated types or an API reference have only OpenAI's or OpenRouter's
OpenAPI spec, which list paths valet answers with 404 and none of valet's own errors. Add
an OpenAPI document that describes exactly what valet exposes.

## Context

Not part of a milestone plan. Came from a question in a Claude Code session (2026-12-05):
can a client use OpenAI's spec with valet? Mostly yes, but it lists many paths valet does
not serve, uses OpenAI's model ids and fields, and has no valet error codes.

- Routes: `ROUTES` in `src/lib.rs` (D14).
- Errors: `ApiError` constructors in `src/error.rs` (D21); check order and statuses in
  `docs/architecture.md` § 2.
- Rate-limit headers: `x-ratelimit-remaining`, `x-ratelimit-reset`, `retry-after`
  (`src/upstream.rs`, D9).
- `/v1/models` filtered per client (D32); other bodies pass through untouched (D2).

Decision (recommendation, taken): bodies are OpenRouter's, so the spec does not copy
their schemas. Request bodies are open objects with only `model` (and `models`) named;
streamed and non-streamed responses are open objects that link to OpenRouter's docs.
The file is JSON, so the test reads it with `serde_json` and needs no new dependency.

## Requirements

- `docs/openapi.json`: OpenAPI 3.1. Server `http://127.0.0.1:8080/v1`; bearer auth (the
  proxy token); the three paths with their methods; for each, every status valet itself
  can return, with the valet error schema `{"error": {message, type, code}}` and the
  codes per status; rate-limit headers; the `/v1/models` response with a `data` array.
- `tests/openapi.rs`: the spec's paths and methods equal `ROUTES`; every `ApiError`
  constructor's status and code appears in the spec (and the test fails when a new
  constructor is added to `src/error.rs` without being listed); every code in the spec
  is one valet can return.
- README "The endpoints" points to the spec; `CHANGELOG.md` line under Unreleased.
- Out of scope: serving the spec over HTTP; full request/response schemas.

## Acceptance Criteria

- [x] `docs/openapi.json` is valid OpenAPI 3.1 (checked with a validator if available)
- [x] `cargo test --test openapi` passes and fails if a route or error code drifts
- [x] README and CHANGELOG updated
- [x] `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`,
      `cargo fmt --check` pass

## Examples

A generated client from `docs/openapi.json` has three operations: `createChatCompletion`,
`createResponse`, `listModels`.

## Implementation notes

- `docs/openapi.json`, `tests/openapi.rs` (5 tests), README "The endpoints", CHANGELOG.
- `info.version` is the document's own revision ("1"), not valet's: D40 keeps the
  version only in `Cargo.toml`.
- `npx @redocly/cli lint docs/openapi.json` (run by Karl, 2026-12-05): valid, one
  warning, `no-unused-components` for `components.responses.NotFound`. Intended: 404 is
  for paths and methods the spec does not list, so no operation references it;
  `tests/openapi.rs` reads it from there.