---
id: "de122242-c0d2-4d24-8514-500daeae2cbf"
number: 2
title: "M0: Cargo project and config loading with validation"
createdAt: "2026-12-03T19:55:36.064341Z"
updatedAt: "2026-12-03T19:59:38.373676Z"
assignees:
- "Claude Code"
categories:
- "m0"
- "config"
priority: "high"
order: 1
---

## Overview

Create the Cargo project and load and validate `valet.toml`, so every later task has a
typed, checked config to build on.

## Context

Plan: docs/plans/m0.md, section T1. Depends on nothing.
Nothing exists yet: the repo has only docs. The config schema is in the plan section "Design → Configuration", the load-time rules in docs/architecture.md § 4.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `Cargo.toml`: package `valet-proxy`, edition 2024, binary `valet` (`src/main.rs`); dependencies from D18 plus `tracing-subscriber`, `url`, `thiserror`.
- `src/config.rs`: the types and defaults in "Configuration" above; `pub fn load(path: &Path) -> Result<Config, ConfigError>` that parses and then calls `validate()`.
- `validate()` enforces: exactly one `[[listen]]`; non-empty `hosts`; address not unspecified (`0.0.0.0`/`::`); exactly one of `key_env`/`key_file`; origins exact (no `*`, not `null`, `scheme://host[:port]` only, no trailing slash); at least one `[[client]]`; unique client names; `token_sha256` 64 hex chars (stored lowercase); header lists lowercased.
- `src/main.rs`: `valet [--config <path>]`, default `~/.config/valet/valet.toml`; on error, print the message to stderr and exit 1. (It does not serve yet.)
- Out of scope: key loading (T2), anything network.

## Acceptance Criteria

- [x] `cargo test` has a test per validation rule, each asserting the error names the offending key.
- [x] A config with an unknown key (e.g. `models` under `[[client]]`) fails to load, with an error naming the key.
- [x] The PRD's example config minus the keys of later milestones (`referer`, `title`, `models`, `requests_per_minute`, client `origins`) loads, and `allow_headers` defaults to the D8 list when omitted.
- [x] `valet --config /nonexistent` exits 1 with a message naming the path.
- [x] `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` pass.

## Examples

```toml
[[listen]]
address = "127.0.0.1:8080"
hosts = ["127.0.0.1:8080"]

[upstream]
key_env = "OPENROUTER_API_KEY"

[cors]
origins = ["https://waos.computer", "http://localhost:5173"]

[[client]]
name = "waos"
token_sha256 = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
```

## Implementation notes

Done 2026-12-03.
- `src/config.rs`: `load()` → `parse()` (serde, `deny_unknown_fields`) → `Config::validate()`. Errors: `ConfigError::{Read, Parse, Invalid}`, each naming the file; `ValidationError { key, message }` names the key, e.g. `client[1].name`, `cors.origins[0]`.
- Origins are checked by comparing the string with `Url::origin().ascii_serialization()`, which catches trailing slashes, paths, default ports and upper case in one rule; the error suggests the right spelling.
- Deviation: `*` is also refused in `cors.allow_headers` / `expose_headers`. It is a legal header-name character, so `HeaderName` accepted `x-*`; the test caught it.
- Deviation: `tower-http` (D18) is not a dependency yet; nothing in M0 needs it so far.
- `src/main.rs`: hand-parsed `--config <path>` / `--config=<path>` / `--help`; on success it prints a one-line summary and exits 0 (serving arrives in T3).
- Tests: 24 unit tests in `src/config.rs`, 4 CLI tests in `tests/cli.rs`.