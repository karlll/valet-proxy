---
id: "0460d6e0-934e-4243-88e5-32ddeaae29b0"
number: 13
title: "M1: valet token new <name>"
createdAt: "2026-12-03T20:43:51.355924Z"
updatedAt: "2026-12-04T19:27:53.461260Z"
assignees:
- "Claude Code"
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

- [x] Unit tests: `generate()` matches `^valet_[0-9a-f]{64}$`; two calls differ; `sha256_hex("test")` = `9f86d0…0a08`.
- [x] `tests/cli.rs`: `valet token new waos` exits 0; the printed token's `sha256_hex` equals the printed `token_sha256`; the printed block parses as a `[[client]]` with `config::parse` when added to a valid config.
- [x] A name with a quote, such as `my "agent"`, produces a block that still parses with that exact name.
- [x] End to end: a token from `valet token new`, with its block in a test config, authenticates (`tests/auth.rs`).
- [x] Standard gates pass.

## Implementation notes

Done 2026-12-04. `src/token.rs`: `generate()` (`valet_` + 64 hex from 32 bytes via `getrandom::fill`, getrandom 0.4), `sha256_hex()`, and `client_block(name, token)`, which quotes the name with the `toml` crate. `pipeline::authenticate` now hashes with `token::sha256_hex`. `src/main.rs`: `Command` enum; `valet token new <name>` prints the design's output to stdout and reads no config; missing, empty or blank name, an unknown token command, or an extra argument → message on stderr, exit 1, nothing on stdout. `--help` lists the subcommand. Unit tests in `token.rs` (form, two differ, `sha256_hex("test")`, any name round-trips through TOML). `tests/cli.rs`: block parses and validates with the printed token's hash; names with `"`, `'`, `\` and spaces; tokens differ; works with no HOME config; usage errors. `tests/auth.rs`: `a_token_from_valet_token_new_authenticates` (real binary → config → 200; one changed digit → 401). Test helper `valet_token_new`. All four gates pass. README quick start step 3 now uses the command; architecture § 2 row 5 names `token::sha256_hex`.