---
id: "9c573cff-dfb9-4757-b365-e25a013b320f"
number: 52
title: "M6: End-to-end and key-leak tests for held tokens"
createdAt: "2026-12-28T19:58:23.460804Z"
updatedAt: "2026-12-28T19:58:32.575606Z"
assignees: []
categories:
- "m6"
- "pipeline"
priority: "high"
order: 4
---

## Overview

Real git through valet uses a held token, and no token leaks (S17).

## Context

Plan section T4 in `docs/plans/m6.md`; S17 in `docs/PRD.md`, architecture § 4's key-leak list. Depends on T2 (#50) and T3 (#51). Existing tests: `tests/git_e2e.rs`, `tests/no_key_leak.rs`, helpers in `tests/common`.

## Requirements

- `tests/git_e2e.rs`: a push with a held token to a fake host that requires it, with no
  login configured in git; a push to a repository the token reaches but the client may
  not is refused 403 by valet.
- `tests/no_key_leak.rs`: with a credential configured, every git path, refusal, the two
  new 502s, a reload to another token and a failed reload; no response body or header, no
  log line (both formats, `trace`), and no request to OpenRouter carries the git token;
  no request to a git host carries the OpenRouter key.

## Acceptance Criteria

- [ ] Both tests pass without the internet.
- [ ] The key-leak test fails if `Login::Held`'s header is copied into a response
      (checked once by hand by breaking it, noted in the implementation notes).
- [ ] Standard gates pass.