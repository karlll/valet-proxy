---
id: "9c573cff-dfb9-4757-b365-e25a013b320f"
number: 52
title: "M6: End-to-end and key-leak tests for held tokens"
createdAt: "2026-12-28T19:58:23.460804Z"
updatedAt: "2026-12-29T11:28:02.678095Z"
assignees:
- "Claude Code"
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

- [x] Both tests pass without the internet.
- [x] The key-leak test fails if `Login::Held`'s header is copied into a response
      (checked once by hand by breaking it, noted in the implementation notes).
- [x] Standard gates pass.

## Implementation notes

- `tests/git_e2e.rs`: a third fake host, c, whose only login is the held token
  (`x-access-token:HELDTOKENMARK-c-0001`); client `held` may read all of c and push to
  `private/w`; `[[git.credential]] c-token` covers `c/private/*`. git's `HOME` has an
  `insteadOf` for c and no credential helper. `a_push_with_a_held_token` clones and
  pushes `private/w` (c sees the held login on `git-receive-pack`), then is refused
  pushing `private/s` with `remote: valet: held may not push to …` and a 403, before c.
  `assert_no_leaks` also checks that the held token is in no git output and no request
  to a or b, and that c gets no valet token and no key.
- `tests/no_key_leak.rs`: `git_secrets_leak_nowhere` now runs with a credential
  configured: host h (only the held token), client `held`, credential `h-token`
  (`h/private/s`, `h/pub/w`), and a fake OpenRouter for one chat. New cases: held
  info/refs, upload-pack, receive-pack, a repository not covered (h gets no login, and
  never the client's own), `502 held, no credential covers it`, the 403 push, a reload
  to another token (`502 held, refused after reload`), a reload back, five failed reloads
  (token file mode 0644, two lines, a control character, missing, the token pasted into
  the config) and a request after them. Checked: no response, log line (both formats,
  `trace`) or reload error has the held token or its encoded login; host a and
  OpenRouter never receive it; h gets the logins in the expected order and no key or
  valet token.
- Broken by hand once: with the relay copying `Login::Held`'s header into the response
  (`x-broken`), `git_secrets_leak_nowhere` fails at `200 held, info/refs has the held
  token`. Reverted.
- Docs: architecture § 4a's key-leak list. No CHANGELOG line: tests only.