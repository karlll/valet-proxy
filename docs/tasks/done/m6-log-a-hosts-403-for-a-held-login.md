---
id: "7483d34a-09b1-4e65-88ce-4cbaef12e73b"
number: 55
title: "M6: Log a host's 403 for a held login"
createdAt: "2026-12-29T18:44:10.840103Z"
updatedAt: "2026-12-29T18:46:32.623734Z"
assignees:
- "Claude Code"
categories:
- "m6"
- "upstream"
priority: "medium"
order: 1
---

## Overview

When a git host answers a held login with 403, valet logs it at `warn`, naming the
credential, and passes the 403 on unchanged.

## Context

Part of M6 (`docs/plans/m6.md`), found in the exit demo (#54, step 4) on 2026-12-29:
GitHub answers a push with a deleted fine-grained token with 403 "Write access to
repository not granted.", not 401, so D56's 502 never fires for a revoked GitHub token.
Karl chose to keep D56 as it is and document the case. Code: `git::relay::forward`
(`src/git/relay.rs`), after the 401 rule; tests in `tests/git_credential.rs`.

## Requirements

- `src/git/relay.rs`: for `Login::Held` and a host status 403, `tracing::warn!` with the
  host and the credential's name; the response is unchanged (status, headers, body).
- `README.md`: a troubleshooting row for GitHub's "Write access to repository not
  granted." with a held token: revoked or deleted, or without Contents write.
- Out of scope: changing the response (D56 stays).

## Acceptance Criteria

- [x] Test: a host 403 for a held login reaches the client unchanged, and the log has the
      warn line with the credential's name and no token.
- [x] Test: a 403 for a client named in no credential logs no such line.
- [x] Standard gates pass.

## Implementation notes

- `src/git/relay.rs`: after the 401 rule, a 403 with `Login::Held` logs `git host
  forbade a request with the held login; its token may be revoked or lack access` at
  `warn` with `host` and `credential`. The response is built as before.
- `tests/git_credential.rs`: the fake host's `deny/…` answers 403 with GitHub's text;
  credential `held` covers `deny/mine`. `a_403_for_a_held_login_passes_and_is_logged`:
  the 403 and body arrive unchanged, the log has one such line, for `test` only (not for
  `browser`, named in no credential), with `credential="held"` and no token.
- Docs: README troubleshooting row, architecture § 2b, `CHANGELOG.md`, plan Log.