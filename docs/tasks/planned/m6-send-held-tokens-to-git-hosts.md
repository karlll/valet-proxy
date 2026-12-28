---
id: "416c70ac-9501-46ec-a10d-edf84e4a77ce"
number: 51
title: "M6: Send held tokens to git hosts"
createdAt: "2026-12-28T19:58:23.365824Z"
updatedAt: "2026-12-28T20:13:15.620076Z"
assignees: []
categories:
- "m6"
- "upstream"
priority: "high"
order: 3
---

## Overview

The relay sends the chosen credential's login and never the client's own, for clients
that use held tokens (D53–D56).

## Context

Plan section T3 in `docs/plans/m6.md` (Design: Credentials, The request; plan choices 1 and 2); decisions D53–D56. Depends on T1 (#49). Existing code: `git::handle` (`src/git/mod.rs`, steps 4–9), `relay::forward`, `relay::TO_HOST` (`src/git/relay.rs`), `GitError` (`src/git/error.rs`), `Rights` (`src/git/rights.rs`), the access log's fields (`src/pipeline.rs`), the fake host in `tests/common`.

## Requirements

- `src/git/credential.rs`: `Credentials::choose` and `Login`.
- `src/git/mod.rs`: choose after step 8 and pass `Login` to `forward`.
- `src/git/relay.rs`: `AUTHORIZATION` out of `TO_HOST`; set from `Login`; the 401 rule.
- `src/git/error.rs`: the two 502 messages of Design, "The request".
- `src/git/relay.rs`: the log of the HTTP client's error text ("git host request
  failed") also has the `Held` login's token replaced by its exact value (moved here
  from #50, 2026-12-28).
- The access log's `credential` field.
- Out of scope: `valet init`.

## Acceptance Criteria

- [ ] Unit tests for `choose`: first match wins; a client not in `clients` gets nothing
      from that credential; a repository outside `repos` gets `None` for a named client
      and `PassThrough` for an unnamed one.
- [ ] Integration tests against the fake host (`tests/git_credential.rs`): the host sees
      the held `Authorization` and not the client's; a named client's own `Authorization`
      never arrives, also where no credential matches; an unnamed client's arrives (M5).
- [ ] A host 401 for a named client is 502 with the right `valet:` line and no
      `WWW-Authenticate`; for an unnamed client the 401 passes as in M5.
- [ ] A client whose `git_read` is `github.com/*` cannot read a repository outside the
      credential's `repos` with the held token.
- [ ] Unit test: the relay's error text with the held token in it is logged redacted.
- [ ] Standard gates pass.