---
id: "324e04a5-98a8-4035-bab0-880b94dbc713"
number: 43
title: "M5: valet init"
createdAt: "2026-12-27T19:38:11.775834Z"
updatedAt: "2026-12-28T12:58:29.293788Z"
assignees:
- "Claude Code"
categories:
- "m5"
- "cli"
priority: "medium"
order: 8
---

## Overview

Take a new user from nothing to a running valet without writing a config by hand (F27, D50).

## Context

Plan: docs/plans/m5.md, section T8 and the design parts “valet init”, plan choice 8. Depends on: #36 (T1).
`parse_args`, `token_new` and `default_config_path` are in `src/main.rs`; `token::generate` and `token::client_block` in `src/token.rs`; `tests/cli.rs` runs the binary. `valet token new` still never writes a file (D23).
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/init.rs` and `src/main.rs`: as in "Design". `valet` without a config file says to
  run `valet init`.
- `src/token.rs`: the block from `valet token new` shows `git_read` and `git_push` as
  comments.

## Acceptance Criteria

- [x] `tests/cli.rs`: `--git`, `--openrouter` and both write a config that loads, with modes
      `0600` and `0700`; neither flag is an error that names them.
- [x] An existing file is left byte for byte as it was, and the exit status is 1.
- [x] Each token is printed once and is in no file.
- [x] After `valet init --git`, plain `valet` starts.
- [x] Standard gates pass.
## Implementation notes

- `src/init.rs` (`plan`, `write`), `Command::Init` in `src/main.rs`; see docs/plans/m5.md T8.
- The git token is printed only inside the `extraHeader` line, so each token appears once.
- `key_file` is `openrouter.key` next to the config, absolute.
- Tests in `tests/cli.rs`: `init_*`, `no_config_points_at_init`, `plain_valet_starts_after_init_git`.