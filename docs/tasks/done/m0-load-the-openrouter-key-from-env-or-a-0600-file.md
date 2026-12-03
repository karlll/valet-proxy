---
id: "51a25db0-77b6-4251-be2b-9ea5ffe090b4"
number: 3
title: "M0: Load the OpenRouter key from env or a 0600 file"
createdAt: "2026-12-03T19:55:36.156659Z"
updatedAt: "2026-12-03T20:03:29.900337Z"
assignees:
- "Claude Code"
categories:
- "m0"
- "config"
priority: "high"
order: 2
---

## Overview

Read the OpenRouter key from the one source the config names, into a type that cannot be
printed, and refuse to start without it (S1, S10, D13).

## Context

Plan: docs/plans/m0.md, section T2. Depends on #2.
Builds on src/config.rs (T1): `Upstream { key_env, key_file }`. Design: plan section "Design → The key"; decisions D13 (key source) and S1/S10 in docs/PRD.md.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/key.rs`: `UpstreamKey(SecretString)` with `bearer() -> HeaderValue` (`set_sensitive(true)`); `load(&Upstream) -> Result<UpstreamKey, KeyError>` as in "The key" above.
- `src/main.rs`: load the key after the config; on `KeyError` print it and exit 1.
- `UpstreamKey` implements neither `Debug` nor `Display` (enforced by a compile-fail doc test or `static_assertions::assert_not_impl_any!`).
- Out of scope: Keychain (M3).

## Acceptance Criteria

- [x] Tests: env set → loads; env unset or empty → error naming the variable; file `0600` → loads with the trailing newline trimmed; file `0644` → error naming the path and mode; empty file → error.
- [x] No `KeyError` message contains the key's value (each test asserts it).
- [x] `UpstreamKey` has no `Debug`/`Display` (checked at compile time).
- [x] Standard gates pass.

## Implementation notes

Done 2026-12-03.
- `src/key.rs`: `UpstreamKey(SecretString)`; `load()` delegates to `load_with_env()`, which takes the env lookup as a closure so tests don't change the process environment (`set_var` is `unsafe` in edition 2024).
- No Debug/Display: `static_assertions::assert_not_impl_any!` (dev-dependency). Checked once by hand: adding `#[derive(Debug)]` breaks the build with E0283.
- Beyond the card: the key must be visible ASCII, checked at load (`KeyError::NotHeaderSafe`), so `bearer()` cannot fail and a key with CR/LF cannot inject headers. Surrounding whitespace is trimmed, not just a trailing newline.
- Zeroing: the raw `String` from the env var or file is zeroized after use, the secret is built with exact capacity so `SecretString::from` does not reallocate, and `bearer()` zeroizes its temporary. Copies outside valet's control remain: the process environment, and the `HeaderValue` bytes handed to `reqwest`.
- Mode check: no group/other bits (`mode & 0o077 == 0`), so 0600 and 0400 pass; follows symlinks.
- `src/main.rs` loads the key after the config and exits 1 if it can't (`tests/cli.rs::missing_key_exits_1_naming_the_variable`).
- Tests: 11 in `src/key.rs`, 1 more in `tests/cli.rs`.