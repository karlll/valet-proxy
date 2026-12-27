---
id: "c5818224-4b39-42e4-aca8-f770542f218a"
number: 37
title: "M5: Parse git requests and check rights"
createdAt: "2026-12-27T19:38:11.188074Z"
updatedAt: "2026-12-27T19:38:11.188074Z"
assignees: []
categories:
- "m5"
- "pipeline"
priority: "high"
order: 2
---

## Overview

The pure part of the relay: which requests are git's, and which repositories a client may
use (D43, D44).

## Context

Plan: docs/plans/m5.md, section T2 and the design parts “The request”. Depends on: #36 (T1).
`policy::Pattern` (`src/policy.rs`) is the `*` matcher of D27; it splits nothing off, suffixes are handled by its callers. `git::handle` (T4) is the user of this code.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/git/request.rs`: `parse`, and the upstream URL built from a `GitRequest`.
- `src/git/rights.rs`: `Rights::from_client`, `Rights::allows(&GitRequest)`. Make
  `policy::Pattern` usable from there.
- Out of scope: HTTP.

## Acceptance Criteria

- [ ] Unit tests: the four accepted forms; refused are `..`, `.`, an empty segment, `%2e`,
      `%2f`, `\`, an upper-case host, another query, a second query parameter, `HEAD`, a
      `POST` with a query, dumb `info/refs` and `/objects/…`.
- [ ] Unit tests for rights: with and without `.git`, a wildcard, wrong case refused, push
      includes read, read does not include push, `info/refs` for `git-receive-pack` needs
      push, `github.com/a*` does not match another host.
- [ ] The upstream URL, parsed again with `url`, has the same host and path.
- [ ] Standard gates pass.