---
id: "ac89706f-b6be-487b-98a2-e4443e9ab362"
number: 50
title: "M6: Redact git hosts' tokens"
createdAt: "2026-12-28T19:58:23.276084Z"
updatedAt: "2026-12-28T20:13:15.834094Z"
assignees:
- "Claude Code"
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
  `redact_keys`. Use it on reload errors, with the running credentials. The relay's log
  of the HTTP client's error text goes through `redact_keys`; the exact value of the
  token a request sends is redacted there in #51 (changed 2026-12-28, see the plan's Log).
- Out of scope: a tracing layer that rewrites every field.

## Acceptance Criteria

- [x] Unit tests: one sample per prefix redacted inside a sentence; a 40-hex commit id
      and short names (`ghp_x`, `glpat-file`) left alone.
- [x] Unit test: a loaded token without a known prefix is redacted by exact value.
- [x] A TOML parse error on a line holding a `github_pat_…` value does not show it.
- [x] Standard gates pass.

## Implementation notes

- `src/key.rs`: `KEY_PREFIXES` (`sk-` and D57's eight), all sharing `KEY_MIN_LEN` = 24.
  Tests: `git_host_tokens_are_redacted`, `commit_ids_and_short_names_are_not_redacted`
  (a 40-hex commit id, `ghp_x`, `glpat-file`, `ghp_token`, a token glued to a word).
- `src/git/credential.rs`: `Credentials::redact` (exact values, then `redact_keys`);
  test `redact_replaces_loaded_tokens_and_key_like_ones`.
- `AppState::reload_from_file` redacts a failed reload's error with the running
  credentials; `tests/reload.rs::a_reload_error_does_not_show_a_running_token` pastes a
  prefix-less token into the config and checks the error.
- `src/git/relay.rs`: "git host request failed" logs `redact_keys` of the error.
- `config::tests::a_parse_error_does_not_show_a_git_token` (a `github_pat_` value);
  `a_token_as_token_file_is_refused_without_showing_it` now uses a `ghp_` value.
- At startup no token is loaded before a config error, so startup errors get prefix
  redaction only.
- Docs: architecture § 4's redaction paragraph; `CHANGELOG.md`.