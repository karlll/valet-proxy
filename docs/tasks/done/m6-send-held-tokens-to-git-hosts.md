---
id: "416c70ac-9501-46ec-a10d-edf84e4a77ce"
number: 51
title: "M6: Send held tokens to git hosts"
createdAt: "2026-12-28T19:58:23.365824Z"
updatedAt: "2026-12-28T20:20:41.824873Z"
assignees:
- "Claude Code"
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

- [x] Unit tests for `choose`: first match wins; a client not in `clients` gets nothing
      from that credential; a repository outside `repos` gets `None` for a named client
      and `PassThrough` for an unnamed one.
- [x] Integration tests against the fake host (`tests/git_credential.rs`): the host sees
      the held `Authorization` and not the client's; a named client's own `Authorization`
      never arrives, also where no credential matches; an unnamed client's arrives (M5).
- [x] A host 401 for a named client is 502 with the right `valet:` line and no
      `WWW-Authenticate`; for an unnamed client the 401 passes as in M5.
- [x] A client whose `git_read` is `github.com/*` cannot read a repository outside the
      credential's `repos` with the held token.
- [x] Unit test: the relay's error text with the held token in it is logged redacted.
- [x] Standard gates pass.

## Implementation notes

- `src/git/credential.rs`: `Login` (`PassThrough`, `Held { credential, header }`,
  `None`), `Credentials::choose`, `Held::basic` (built per request, sensitive, buffers
  zeroed), a small RFC 4648 encoder `base64_into` (no new dependency), `Login::redact`.
  `rights::Entry` is now `pub(crate)` and also matches a credential's `repos`.
- The relay holds the token only as the encoded `Basic` value (D58), so `Login::redact`
  replaces that encoded form; it is the only form the HTTP client ever has.
- `src/git/relay.rs`: `TO_HOST` lost `AUTHORIZATION`; `forward(…, login: &Login)` sets it;
  401 with `Held` or `None` → `GitError::login_refused` / `GitError::no_login`, logged
  as "git host refused the login" with the credential's name.
- `src/git/mod.rs`: `choose` after step 8; `GitCredential` on the response;
  `pipeline::access_log` writes `credential`.
- Tests: unit tests in `src/git/credential.rs` (`base64_matches_rfc_4648`,
  `the_first_matching_credential_wins`, `a_credential_serves_only_the_clients_it_names`,
  `a_repository_outside_repos_gets_none_for_a_named_client`,
  `a_held_login_is_redacted_from_error_text`); `tests/git_credential.rs` (7 tests: held
  login replaces the client's, broad `git_read` does not widen the token, pass-through
  for an unnamed client, both 502s without `WWW-Authenticate`, an unnamed client's 401
  passes, the access log's `credential`). `tests/git_forward.rs` passes unchanged: its
  client is named in no credential.
- Docs: architecture § 2b (the login, step 9, the relay's redaction), README's access-log
  paragraph, `CHANGELOG.md`.