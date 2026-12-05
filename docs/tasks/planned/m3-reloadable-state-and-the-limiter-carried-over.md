---
id: "56e9b44b-4dc8-497d-a014-c34382b1c017"
number: 26
title: "M3: Reloadable state and the limiter carried over"
createdAt: "2026-12-05T09:56:56.697079Z"
updatedAt: "2026-12-05T09:56:56.697079Z"
assignees: []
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

- [ ] `tests/reload.rs`, each calling `AppState::reload` on a running test valet: a
  removed client's token → 401 on the next request; an added client works; a changed
  `models` applies; an origin removed from `[cors].origins` → 403; a changed key reaches
  the fake upstream on the next request; a stream started before the reload by a
  removed client delivers every chunk and `[DONE]`.
- [ ] `Reloaded.needs_restart` lists `listen` and `log` when those changed, and nothing
  otherwise.
- [ ] Limiter unit tests: after `reconfigure` a client with tokens used keeps its
  count, capped at a lower rate; a new client is full; a removed client is unknown.
- [ ] All existing tests pass; standard gates pass.