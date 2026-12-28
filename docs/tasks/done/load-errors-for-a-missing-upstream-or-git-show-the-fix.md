---
id: "d36958c7-c1aa-41f7-9354-51634ce33517"
number: 47
title: "Load errors for a missing [upstream] or [git] show the fix"
createdAt: "2026-12-28T18:55:44.582686Z"
updatedAt: "2026-12-28T18:57:36.636439Z"
assignees:
- "Claude Code"
categories:
- "standalone"
- "config"
priority: "medium"
order: 1
---

## Overview

When a client uses a service the config doesn't turn on, the load error names the missing
table but not how to add it. Make both errors show the fix, and make the block from
`valet token new` say that `models` needs `[upstream]`.

## Context

Not part of a milestone plan. Found by Karl in the M5 exit demo (#45, 2026-12-28): a
config from `valet init --git`, plus a client for models from `valet token new`, failed with
`client[1].models: needs an [upstream] table with the OpenRouter key`, without saying what
to write.

- `Config::validate_clients` (`src/config.rs`): the `[upstream]` check for `models` and
  `extras`, and the `[git]` check for `git_read` and `git_push`.
- `token::client_block` (`src/token.rs`): the `git_read` comment already says "needs [git]";
  `models` has no such comment.

## Requirements

- The `[upstream]` error adds: `add [upstream] with key_file = "<path to the key file>" (or
  key_env), or remove <field> for a client for git only`.
- The `[git]` error adds: `add [git] with hosts = ["github.com"] (the hosts git may reach)`.
- The `models` line of `client_block` says `needs [upstream]`. README's copy of the block
  follows.
- Out of scope: other load errors.

## Acceptance Criteria

- [x] `src/config.rs` tests: both errors name the key and contain their fix.
- [x] The block from `valet token new` still parses and loads (`tests/cli.rs`), and README's
      copy matches it.
- [x] `CHANGELOG.md` has a line.
- [x] Standard gates pass: `cargo build`, `cargo test`,
      `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Examples

```
valet: invalid config file /Users/you/.config/valet/valet.toml: `client[1].models`: needs an [upstream] table with the OpenRouter key: add [upstream] with key_file = "<path to the key file>" (or key_env), or remove models for a client for git only
```
## Implementation notes

- `Config::validate_clients`: both messages extended; `a_clients_rights_need_their_service` checks the key and the fix for all four fields.
- `token::client_block`: `models` comment starts `needs [upstream];`; README copy updated. `tests/cli.rs` still loads the block.
- Checked with the binary: a git-only config plus a `valet token new` block gives the message in Examples.