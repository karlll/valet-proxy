---
id: "32a9b93b-6e4a-4d85-a623-d497e7cc4725"
number: 36
title: "M5: Config for git, and inference made optional"
createdAt: "2026-12-27T19:38:11.095665Z"
updatedAt: "2026-12-27T19:38:11.095665Z"
assignees: []
categories:
- "m5"
- "config"
priority: "high"
order: 1
---

## Overview

Add `[git]` and the client's git keys, and let valet run without OpenRouter (D41, D44, D49).

## Context

Plan: docs/plans/m5.md, section T1 and the design parts “Config”. Depends on: nothing.
`Config.upstream` is a plain `Upstream` and `Client.models` is required by `validate_clients` (`src/config.rs`). `Live.key` is an `UpstreamKey` (`src/lib.rs`), loaded by `key::load(&config.upstream)` in `src/main.rs` and in `AppState::reload_from_file`. `Limiter::new` and `Limiter::reconfigure` (`src/ratelimit.rs`) take `&[Client]` and read `requests_per_minute`. `upstream::forward` uses `live.key` and `live.config.upstream`.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/config.rs`: the types, defaults and load errors in "Design", "Config". The hint for
  a missing `models` also mentions `git_read`.
- `src/lib.rs`: `Live.key: Option<UpstreamKey>`; `/v1` answers 404 without `[upstream]`,
  its preflights 403. `reload` applies plan choice 9.
- `src/main.rs`: load a key only with `[upstream]`; the `valet listening` line names the
  services.
- `src/ratelimit.rs`: `Limiter` built from names and rates, so there can be one per service.
- Out of scope: serving `/git/`.

## Acceptance Criteria

- [ ] Every existing config in the tests and the README loads unchanged, with no git rights.
- [ ] A git-only config starts without a key; with `[upstream]` and no key valet still
      refuses to start (S10).
- [ ] A config test for each load error in "Design".
- [ ] `tests/reload.rs`: adding and removing `[git]` and `[upstream]` takes effect; a client
      keeps both its buckets.
- [ ] Standard gates pass.