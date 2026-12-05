---
id: "56e9b44b-4dc8-497d-a014-c34382b1c017"
number: 26
title: "M3: Reloadable state and the limiter carried over"
createdAt: "2026-12-05T09:56:56.697079Z"
updatedAt: "2026-12-05T10:03:24.244412Z"
assignees:
- "Claude Code"
categories:
- "m3"
- "pipeline"
priority: "high"
order: 2
---

## Overview

Make what the config and key decide replaceable while valet runs, with one snapshot per
request, so a later SIGHUP (T3) can swap it (D36, plan choices 1–2).

## Context

Plan: docs/plans/m3.md, section T2 and "Design" (Reloadable state, Rate limiter). Depends on: nothing. #27 (SIGHUP) builds on it.
Today `AppState` (`src/lib.rs`) is an `Arc<Inner>` holding `config`, `key`, `timeouts`, `http`, `policies` and `limiter`, all fixed at startup; `pipeline::front`/`auth` (`src/pipeline.rs`) and `upstream::forward` (`src/upstream.rs`) read them through `state.config()`, `state.key()`, `state.policy()`. `ratelimit::Limiter` (`src/ratelimit.rs`) holds a `Mutex<HashMap<String, Bucket>>`. Decision D36 (architecture § 5) fixes the reload semantics; plan choices 1–2 fix the shape: `Live` behind `RwLock<Arc<Live>>`, one snapshot per request taken in `front` and carried as a request extension.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/lib.rs`: `Live`, `AppState::live()`, `AppState::reload()`, `Reloaded`, as in
  "Design". `AppState::new` builds the first `Live`; `with_timeouts` keeps working.
- `src/pipeline.rs`: `front` takes `state.live()` once and inserts the `Arc<Live>` into
  the request's extensions; `front` and `auth` read config from it.
- `src/upstream.rs`: `forward` reads config, key and policy from the request's
  `Arc<Live>`; a stream keeps it until it ends.
- `src/ratelimit.rs`: `Limiter::reconfigure`, with unit tests (capped, kept, new full,
  removed gone).
- `src/config.rs`: `PartialEq` on `Listen` and `Log`.
- Out of scope: signals and loading (T3).

## Acceptance Criteria

- [x] `tests/reload.rs`, each calling `AppState::reload` on a running test valet: a
  removed client's token → 401 on the next request; an added client works; a changed
  `models` applies; an origin removed from `[cors].origins` → 403; a changed key reaches
  the fake upstream on the next request; a stream started before the reload by a
  removed client delivers every chunk and `[DONE]`.
- [x] `Reloaded.needs_restart` lists `listen` and `log` when those changed, and nothing
  otherwise.
- [x] Limiter unit tests: after `reconfigure` a client with tokens used keeps its
  count, capped at a lower rate; a new client is full; a removed client is unknown.
- [x] All existing tests pass; standard gates pass.

## Implementation notes

- `src/lib.rs`: `Live { config, key, policies }` with `Live::new` and `policy()`; `AppState` holds `RwLock<Arc<Live>>`, `timeouts`, `http`, `limiter`. `AppState::live()`, `AppState::reload(config, key) -> Reloaded { clients, needs_restart }`. `config()`, `key()`, `policy()` on `AppState` are gone.
- `reload` compares the new `[[listen]]`/`[log]` with the running snapshot and then **copies the running ones into the new `Live`**, so a `hosts` change is not silently applied by the Host check while the log says it needs a restart (D36). As a result the running snapshot always holds the startup values, and a change still pending from an earlier reload is reported again.
- `src/pipeline.rs`: `front` takes `state.live()` once and inserts the `Arc<Live>` before `next.run`; `pipeline::snapshot(state, req)` reads it (current one as a fallback); `auth` uses it.
- `src/upstream.rs`: `forward` reads base URL, attribution, key and policy from the snapshot; the streamed body holds a clone of the `Arc<Live>` until it ends.
- `src/ratelimit.rs`: `Limiter::reconfigure` — a used bucket keeps its tokens capped at the new rate and refills at the new rate; a never-used bucket (and a new client) is full at the new rate; removed clients are dropped. Tests: `reconfigure_keeps_a_used_bucket_capped_at_a_lower_rate`, `reconfigure_raises_an_unused_bucket_to_the_new_rate`, `reconfigure_starts_a_new_client_full_and_forgets_a_removed_one`.
- `src/config.rs`: `PartialEq` on `Listen` and `Log`.
- `tests/reload.rs` (8 tests): the six cases from the criteria, `listen_and_log_changes_need_a_restart`, and `a_listen_change_does_not_apply_until_restart`. `tests/common`: `TestValet::state` and `TestValet::reload(builder, key)`.
- `docs/architecture.md` § 2 describes `Live` and the reload.