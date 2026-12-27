---
id: "32a9b93b-6e4a-4d85-a623-d497e7cc4725"
number: 36
title: "M5: Config for git, and inference made optional"
createdAt: "2026-12-27T19:38:11.095665Z"
updatedAt: "2026-12-27T19:41:56.250758Z"
assignees:
- "Claude Code"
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

- [x] Every existing config in the tests and the README loads unchanged, with no git rights.
- [x] A git-only config starts without a key; with `[upstream]` and no key valet still
      refuses to start (S10).
- [x] A config test for each load error in "Design".
- [x] `tests/reload.rs`: adding and removing `[git]` and `[upstream]` takes effect; a client
      keeps both its buckets.
- [x] Standard gates pass.

## Implementation notes

- `src/config.rs`: `Config.upstream` and `Config.git` are `Option`s; `Client` has `git_read`, `git_push`, `git_requests_per_minute`; `Client::has_git_rights()`, `Config::services()`, `Config::listens_on_loopback()`. Validation stores hosts, and the host part of patterns, in lower case.
- `check_git_host` lets `url` decide what is an address (`127.1`, `0x7f000001`), then allows only `a-z 0-9 - .`, because `url` also takes `*.github.com` as a domain. Port 443 must be left out.
- Without `[upstream]`, `pipeline::auth` answers 404 before the token check, and `cors::check_preflight` knows no `/v1` route. `key::load_optional` gives `None`.
- `Limiter::new` and `reconfigure` take `(name, per minute)` pairs. `AppState::git_limiter()` is the second one; nothing takes from it until #39.
- A client with git rights only gets 403 `model_not_allowed` on chat and Responses, and an empty list from `/v1/models`.
- `AppState::reload_from_file` refuses `[git]` when the running `[[listen]]` is not loopback.
- Tests: `tests/services.rs` (new), three more in `tests/reload.rs`, one in `tests/cli.rs`, and the config tests, which also load the PRD's git example. `ConfigBuilder` has `inference` and `git_hosts`.
- No changelog entry yet: `[git]` does nothing a user can see before #39 and #40. It is written with #45.