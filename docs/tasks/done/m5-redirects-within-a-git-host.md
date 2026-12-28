---
id: "5a00d2ce-f497-4afc-89bd-fe45d7a17960"
number: 41
title: "M5: Redirects within a git host"
createdAt: "2026-12-27T19:38:11.585462Z"
updatedAt: "2026-12-28T12:23:46.979164Z"
assignees:
- "Claude Code"
categories:
- "m5"
- "upstream"
priority: "medium"
order: 6
---

## Overview

Let renamed repositories work, without a login ever following a redirect to another host
(S14).

## Context

Plan: docs/plans/m5.md, section T6 and the design parts “The relay” (redirects), S14 in `docs/PRD.md`. Depends on: #40 (T5).
The relay's client follows no redirects. The browser sees every git host as valet's one origin, so it would send a login along with a redirect; that is why another host is refused.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/git/relay.rs`: the redirect rule in "Design"; `Location` may be relative.

## Acceptance Criteria

- [x] `tests/git_redirect.rs`: a move within the host comes back rewritten, and with the
      right `Host` when valet was called as `host.docker.internal:<port>`.
- [x] 502 for: another host, another port, `http:`, a path that is not git's, another
      service, a redirected `POST`. The message names the host and holds no path or query.
- [x] The rewritten request passes the rights check again: a move to a repository the
      client may not read is 403.
- [x] Standard gates pass.

## Implementation notes

- `src/git/relay.rs`: `redirect()` is the rule, a pure function with unit tests against
  `https:` hosts (relative, absolute, `:443`, upper case, fragment, `http:`, every 502).
  `forward()` takes the request's `Host` to build the valet URL.
- Checked in the order host, scheme, port, so `http://github.com/…` gets the `http:`
  message, not "another host". Four 502 reasons besides "another host" were added to
  `GitError` and the plan's "Errors" table.
- A passed-on redirect keeps the host's status and has an empty body.
- `tests/git_redirect.rs`: the fake host is `http:`, so there `https:` is the other
  scheme. T5's placeholder `a_redirect_is_502_for_now` is gone.