---
id: "ac89706f-b6be-487b-98a2-e4443e9ab362"
number: 50
title: "M6: Redact git hosts' tokens"
createdAt: "2026-12-28T19:58:23.276084Z"
updatedAt: "2026-12-28T19:58:32.352236Z"
assignees: []
categories:
- "m6"
- "logging"
priority: "high"
order: 2
---

## Overview

Messages that repeat outside text never show a git host's token (D57).

## Context

Plan section T2 in `docs/plans/m6.md`; decision D57 (extends D39). Depends on T1 (#49) for `Credentials`. Existing code: `looks_like_key`, `redact_keys`, `REDACTED`, `KEY_MIN_LEN` (`src/key.rs`); `config::parse` redacts TOML errors; relay errors in `src/git/relay.rs` and `src/git/error.rs`.

## Requirements

- `src/key.rs`: `looks_like_key` also matches the prefixes of D57, each with a minimum
  length so that a file named `ghp_token` is left alone; `REDACTED` unchanged.
- `src/git/credential.rs`: `Credentials::redact`, exact values first, then
  `redact_keys`. Use it where the relay logs or returns the HTTP client's error text, and
  on startup and reload errors once credentials are loaded.
- Out of scope: a tracing layer that rewrites every field.

## Acceptance Criteria

- [ ] Unit tests: one sample per prefix redacted inside a sentence; a 40-hex commit id
      and short names (`ghp_x`, `glpat-file`) left alone.
- [ ] Unit test: a loaded token without a known prefix is redacted by exact value.
- [ ] A TOML parse error on a line holding a `github_pat_…` value does not show it.
- [ ] Standard gates pass.