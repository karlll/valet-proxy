---
id: "967a0fbf-69cc-4fbc-a14e-5e9d386a9a0c"
number: 27
title: "M3: Reload on SIGHUP"
createdAt: "2026-12-05T09:56:56.791776Z"
updatedAt: "2026-12-05T10:06:18.459972Z"
assignees:
- "Claude Code"
categories:
- "m3"
- "cli"
priority: "high"
order: 3
---

## Overview

Turn SIGHUP into a reload of the config file and the key (F18, D36, plan choices 3–4).

## Context

Plan: docs/plans/m3.md, section T3 and "Design" (SIGHUP). Depends on #26 (`AppState::reload`).
`src/main.rs`: `run()` loads the config (`config::load`, which parses and validates) and the key (`key::load`), then serves with `axum::serve(...).with_graceful_shutdown(shutdown_signal())`; `shutdown_signal` already listens for SIGTERM with `tokio::signal::unix`. `tests/cli.rs` runs the real binary (see `run_valet_with_log_format` for starting it on a free port with a fake upstream). Decision D36; plan choices 3–4 (`key_env` re-reads the same value).
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/main.rs`: a task that waits for SIGHUP (unix) and runs `config::load`,
  `key::load`, then `AppState::reload`; logs as in "Design". It stops with the server.
- A reload error never contains key material (S1): it is the startup error text.
- Out of scope: reloading listeners or the log format (D36); a reload command.

## Acceptance Criteria

- [x] `tests/cli.rs` (unix): start `valet` on a config with two clients; remove one from
  the file; `kill -HUP <pid>`; within 5 s its token gets 401 and the other's still 200;
  the log has `config reloaded`.
- [x] Same setup, the file made invalid, SIGHUP: valet keeps serving with the old
  config, and the log has `reload failed` naming the key that is wrong.
- [x] A `[[listen]]` change on reload logs a `needs a restart` warning and the old
  listener keeps serving.
- [x] Standard gates pass.

## Implementation notes

- `src/main.rs`: `spawn_reload_on_sighup` installs the SIGHUP stream before `axum::serve` (so a SIGHUP after startup never terminates valet) and spawns a task that runs `reload` per signal; the task is aborted when the server returns. Non-unix: no task.
- `reload` logs `info "config reloaded"` (config, clients, origins), one `warn "a change to [[listen]]/[log] needs a restart; the running one stays"` per `needs_restart` entry, or `error "reload failed; keeping the running config"` with the startup error text (file and key name, no key material).
- `tests/cli.rs`: `RunningValet` (real binary, stderr collected live, `kill -HUP`); tests `sighup_reloads_the_config_file`, `sighup_with_an_invalid_file_keeps_serving` (also asserts the test key is not in the log), `sighup_with_a_listen_change_warns_and_keeps_the_listener`.
- Docs: README status line and revoke step mention `kill -HUP`; `valet token new` says "restart valet (or send it SIGHUP)"; architecture § 1 describes the signal path. The README reload section is T6 (#30).
- All four gates pass.