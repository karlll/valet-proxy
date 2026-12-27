---
id: "5a00d2ce-f497-4afc-89bd-fe45d7a17960"
number: 41
title: "M5: Redirects within a git host"
createdAt: "2026-12-27T19:38:11.585462Z"
updatedAt: "2026-12-27T19:38:11.585462Z"
assignees: []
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

- [ ] `tests/git_redirect.rs`: a move within the host comes back rewritten, and with the
      right `Host` when valet was called as `host.docker.internal:<port>`.
- [ ] 502 for: another host, another port, `http:`, a path that is not git's, another
      service, a redirected `POST`. The message names the host and holds no path or query.
- [ ] The rewritten request passes the rights check again: a move to a repository the
      client may not read is 403.
- [ ] Standard gates pass.