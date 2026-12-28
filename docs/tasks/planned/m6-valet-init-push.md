---
id: "b8998e1a-0436-4fbf-a2a5-dbb9c366c226"
number: 53
title: "M6: valet init --push"
createdAt: "2026-12-28T19:58:23.551287Z"
updatedAt: "2026-12-28T19:58:32.687026Z"
assignees: []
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

- [ ] Unit tests: the written config validates; the credential covers only that
      repository and names only the git client; the message holds the token-file path
      and `chmod 600`, and still no credential helper.
- [ ] `--push` without `--git`, or with `owner/*`, is a usage error.
- [ ] Standard gates pass.