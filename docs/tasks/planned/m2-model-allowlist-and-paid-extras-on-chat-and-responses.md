---
id: "32c80420-211c-4502-89e0-3fb8892b02d3"
number: 18
title: "M2: Model allowlist and paid extras on chat and Responses"
createdAt: "2026-12-04T20:08:02.127765Z"
updatedAt: "2026-12-04T20:08:02.127765Z"
assignees: []
categories:
- "m2"
- "pipeline"
priority: "high"
order: 3
---

## Overview

Check every chat and Responses body against the client's models and extras before it
goes upstream (F13, D1, D27–D29, D33, D34).

## Context

Plan: docs/plans/m2.md, section T3. Depends on #16.
Builds on `upstream::forward` in `src/upstream.rs` (step 7: body read with `to_bytes`, parsed as a `serde_json::Map`), `AppState` in `src/lib.rs`, `ApiError` in `src/error.rs`. Decisions D1, D27, D28, D29, D33, D34; plan sections "The policy", choices 1, 2 and 5.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/policy.rs`: `Pattern`, `Policy`, `Refusal` as in "The policy"; unit tests there.
- `src/lib.rs`: `AppState` builds a `Policy` per client at startup; `AppState::policy(name)`.
- `src/upstream.rs`: `forward` runs `check_body` on the parsed map (choice 2) for `CHAT`
  and `RESPONSES`; sets `RequestedModel` on the response; refusals logged at `info`.
- `src/error.rs`: `model_not_allowed(id)`, `model_required()`, `extra_not_allowed(name)`,
  `invalid_request(msg)`, per choice 5.
- Out of scope: `/v1/models` (T4); fields outside D33's list.

## Acceptance Criteria

- [ ] Unit tests (`policy.rs`): `*` matches across `/`; `anthropic/*` matches `anthropic/claude-x` but not `openai/x`; `openai/gpt-*` matches `openai/gpt-5`; an exact pattern matches only itself; `a/b:free`, `:floor`, `:exacto` allowed; `:online` needs `web_search`; `:nitro` needs `nitro`; `:thinking` refused; `a/b:free:online` needs `web_search`.
- [ ] Unit tests: each `check_body` rule in "The policy", including `plugins` with `enabled: false`, `tools` with `function` only, a tool with no `type`, `web_search_options: null` (fine).
- [ ] `tests/policy.rs` (fake upstream): an allowed model reaches upstream with the exact bytes sent; `model` outside → 403 `model_not_allowed`; a bad id hidden in `models` → 403; no `model` → 403; `plugins: [{"id":"web"}]` → 403 `extra_not_allowed`, allowed with `extras = ["web_search"]`; `:online` → 403; `tools: [{"type":"openrouter:datetime"}]` → 403, allowed with `tool:openrouter:datetime`; the same checks on `/v1/responses`. Nothing refused reaches upstream.
- [ ] Each 403 to an allowed origin carries CORS headers.
- [ ] Standard gates pass.