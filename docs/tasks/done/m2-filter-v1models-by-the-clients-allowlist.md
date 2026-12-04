---
id: "c429fe28-22ff-4305-a774-fdc5b2e9151d"
number: 19
title: "M2: Filter /v1/models by the client's allowlist"
createdAt: "2026-12-04T20:08:02.218948Z"
updatedAt: "2026-12-04T20:22:44.510981Z"
assignees:
- "Claude Code"
categories:
- "m2"
- "upstream"
priority: "medium"
order: 4
---

## Overview

Show each client only the models it may call (D32), so agents don't choose a model that
then gets a 403.

## Context

Plan: docs/plans/m2.md, section T4. Depends on #18 (uses `Policy::model_allowed`).
Builds on `upstream::forward` for `MODELS` (query string appended; response streamed with `idle_limited`) and the fake upstream's `/models` handler in `tests/common/mod.rs`. Decision D32; plan section "`/v1/models` filter", choice 5.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/upstream.rs`: for `MODELS`, the filter as in "`/v1/models` filter"; 16 MiB cap.
- `src/error.rs`: `upstream_invalid_response()` → 502 `api_error`.
- `tests/common/mod.rs`: the fake upstream's models reply can be set (a list of ids, or raw bytes).
- Out of scope: caching the list.

## Acceptance Criteria

- [x] `tests/models.rs`: upstream lists `anthropic/a`, `anthropic/b:free`, `openai/c`, `x/y:batch`; a client with `models = ["anthropic/*"]` gets `anthropic/a` and `anthropic/b:free`, other fields of each entry unchanged, and top-level fields other than `data` kept.
- [x] `models = ["*"]` gets every entry but `x/y:batch` (suffix not allowed).
- [x] Upstream 500 with a body → passed through unchanged; upstream 200 with a non-JSON body → 502 `upstream_invalid_response`; a body over 16 MiB → 502.
- [x] The query string still reaches upstream (M1 test still passes).
- [x] Standard gates pass.

## Implementation notes

- `src/upstream.rs`: `Endpoint.filters_models` (set on `MODELS`); `read_capped` reads the 200 body through `idle_limited` up to `MAX_MODELS_BYTES` (16 MiB); `filter_models` keeps `data` entries whose string `id` passes `Policy::model_allowed` (no `id` → dropped). Failures log `upstream model list not usable` at `warn` with a reason, never the body.
- `Cargo.toml`: serde_json `preserve_order`, so field order survives the rewrite.
- `src/error.rs`: `upstream_invalid_response()`.
- `tests/common/mod.rs`: `models_list(ids)` for `Reply::Json(200, …)`; raw bytes through `Reply::Json` text.
- `tests/models.rs`: 8 new tests (filter, `*` vs `:batch`, per-client list with CORS, 500 passthrough, non-JSON / wrong shape / over-cap → 502, exactly-at-cap → 200, body not logged).
- README and architecture § 2 step 9, § 4 updated.