---
id: "51a25db0-77b6-4251-be2b-9ea5ffe090b4"
number: 3
title: "M0: Load the OpenRouter key from env or a 0600 file"
createdAt: "2026-12-03T19:55:36.156659Z"
updatedAt: "2026-12-03T19:55:36.156659Z"
assignees: []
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

- [ ] Tests: env set → loads; env unset or empty → error naming the variable; file `0600` → loads with the trailing newline trimmed; file `0644` → error naming the path and mode; empty file → error.
- [ ] No `KeyError` message contains the key's value (each test asserts it).
- [ ] `UpstreamKey` has no `Debug`/`Display` (checked at compile time).
- [ ] Standard gates pass.