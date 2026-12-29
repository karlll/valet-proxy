---
id: "695c9268-1246-4fd1-8ee0-3b65fbff5d86"
number: 54
title: "M6: README, architecture and the exit check"
createdAt: "2026-12-28T19:58:23.641926Z"
updatedAt: "2026-12-29T18:47:29.454331Z"
assignees:
- "Claude Code"
categories:
- "m6"
- "docs"
priority: "medium"
order: 6
---

## Overview

Reader docs describe held tokens, and Karl runs the demo.

## Context

Plan section T6 and the Test plan in `docs/plans/m6.md`. Depends on T4 (#52) and T5 (#53). Docs: `README.md` (Logins, troubleshooting table), `docs/architecture.md` § 2b and § 4, `docs/PRD.md` F28, S17, threat table, `CHANGELOG.md`; `tests/readme.rs` checks README's config examples.

## Requirements

- `README.md`: Logins rewritten around held tokens for sandboxes (D52's helpers kept for
  git outside a sandbox); that a client named in a credential never sends its own login
  (D55); `username` per host; troubleshooting rows for the two new 502s.
- `docs/architecture.md`: § 2b (choosing the login, `Login`, the 401 rule), § 4's
  key-leak list; drop the *(planned, M6)* marks.
- `docs/PRD.md`: F28, S17 and the threat table no longer planned.
- `CHANGELOG.md`: lines under `## [Unreleased]` (in each task's commit; checked here).
- The exit check below; a Log entry on the demo; status `done`.

## Acceptance Criteria

- [x] `tests/readme.rs` passes with the new config example.
- [x] Hand check by Karl: the demo in "Test plan".
- [x] Standard gates pass.

## Implementation notes

- README: Logins rewritten (tokens held by valet first, with an example `tests/readme.rs`
  loads; per-host helpers kept under "Outside a sandbox"), troubleshooting rows for both
  502s, token-file errors and GitHub's 403 (#55), reload covers token files, quick start
  mentions `--push`.
- architecture § 2b (status line, diagram, the 403 log), § 4a's key-leak list (#52);
  PRD F23, F28, S17 and the threat table; PLAN.md M6 done.
- Demo by Karl on 2026-12-29: steps 1–3 as expected; step 4 got GitHub's 403 for a
  deleted token instead of a 401, which led to #55 (D56 kept, by Karl's choice); step 5
  skipped by Karl, covered by `tests/no_key_leak.rs`. Details in the plan's Log.