---
id: "0460d6e0-934e-4243-88e5-32ddeaae29b0"
number: 13
title: "M1: valet token new <name>"
createdAt: "2026-12-03T20:43:51.355924Z"
updatedAt: "2026-12-03T20:43:51.355924Z"
assignees: []
categories:
- "m1"
- "cli"
priority: "medium"
order: 5
---

## Overview

Make a new proxy token in one command, printing it once with the `[[client]]` block to
paste into `valet.toml` (D23).

## Context

Plan: docs/plans/m1.md, section T5. Depends on nothing.
Builds on `src/main.rs` (hand-parsed args, `--config`) and `pipeline::authenticate` in `src/pipeline.rs` (SHA-256 hex of the token). Decision D23; plan section "`valet token new`" and choice 6. The test harness constant `TOKEN_SHA256` is the hash of "test".
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/token.rs`: `pub fn generate() -> String` (`valet_` + 64 lowercase hex from 32 bytes of `getrandom`); `pub fn sha256_hex(token: &str) -> String`. `pipeline::authenticate` uses `sha256_hex` too, so the two can't drift apart.
- `src/main.rs`: `valet token new <name>`; output as in the design; the name is TOML-quoted; a missing or empty name → usage error, exit 1. `--help` lists the subcommand.
- Out of scope: editing the config (D23); revoking (delete the block and restart).

## Acceptance Criteria

- [ ] Unit tests: `generate()` matches `^valet_[0-9a-f]{64}$`; two calls differ; `sha256_hex("test")` = `9f86d0…0a08`.
- [ ] `tests/cli.rs`: `valet token new waos` exits 0; the printed token's `sha256_hex` equals the printed `token_sha256`; the printed block parses as a `[[client]]` with `config::parse` when added to a valid config.
- [ ] A name with a quote, such as `my "agent"`, produces a block that still parses with that exact name.
- [ ] End to end: a token from `valet token new`, with its block in a test config, authenticates (`tests/auth.rs`).
- [ ] Standard gates pass.