---
id: "b8998e1a-0436-4fbf-a2a5-dbb9c366c226"
number: 53
title: "M6: valet init --push"
createdAt: "2026-12-28T19:58:23.551287Z"
updatedAt: "2026-12-29T11:34:38.034920Z"
assignees:
- "Claude Code"
categories:
- "m6"
- "cli"
priority: "medium"
order: 5
---

## Overview

`valet init --git --push <owner>/<repo>` writes a config whose client may push to that
repository with a token held by valet (D60, plan choice 3).

## Context

Plan section T5 in `docs/plans/m6.md` (plan choices 3 and 4); decision D60, D50. Depends on T1 (#49). Existing code: `init::plan`, `init::render`, `init::message` (`src/init.rs`), `parse_init_args` and `USAGE` (`src/main.rs`); the test `git_settings_have_no_credential_helper` must keep passing.

## Requirements

- `src/main.rs`: parse `--push`, which needs `--git` and an `owner/repo` without `*`.
- `src/init.rs`: the client's `git_push`, the `[[git.credential]]`, and the message:
  create a fine-grained token with Contents read and write on that repository, write it
  to `<dir>/github.token`, `chmod 600`, then start valet. `init` never reads or writes
  the token.
- Out of scope: other hosts than `github.com`.

## Acceptance Criteria

- [x] Unit tests: the written config validates; the credential covers only that
      repository and names only the git client; the message holds the token-file path
      and `chmod 600`, and still no credential helper.
- [x] `--push` without `--git`, or with `owner/*`, is a usage error.
- [x] Standard gates pass.

## Implementation notes

- `src/init.rs`: `Services.push: Option<String>` (no longer `Copy`; `plan` takes
  `&Services`), `check_push` (`owner/repo`, each part `[A-Za-z0-9._-]`, not `.`/`..`),
  `PUSH_CREDENTIAL` (`github`) and `PUSH_TOKEN_FILE` (`github.token`, next to the
  config). `render` writes `git_push = ["github.com/<repo>"]` and one
  `[[git.credential]]` for `waos-git` alone; `username` is left to its default. The
  message gives the fine-grained token's settings, `printf … > <file>` and `chmod 600`,
  and never says "credential". Without `--push`, the comment and message no longer say
  valet holds no login; they point to `--push` and the README.
- `src/main.rs`: `--push <repo>` and `--push=<repo>`; without `--git` or with a bad
  repository a usage error (exit 1). `USAGE` updated.
- Tests: `init::tests::{push_adds_one_credential_for_that_repository,
  push_says_how_to_store_the_token_and_prints_no_helper,
  without_push_there_is_no_credential, check_push_takes_owner_slash_repo_only}`;
  `git_settings_have_no_credential_helper` unchanged and passing. `tests/cli.rs`:
  `init_push_usage_errors_exit_1`, `init_push_names_the_token_file_and_never_writes_it`
  (valet then refuses to start: `cannot read token file`).
- Docs: README § 2 (a bullet on `--push`), `CHANGELOG.md`.