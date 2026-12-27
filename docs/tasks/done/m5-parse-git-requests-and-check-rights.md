---
id: "c5818224-4b39-42e4-aca8-f770542f218a"
number: 37
title: "M5: Parse git requests and check rights"
createdAt: "2026-12-27T19:38:11.188074Z"
updatedAt: "2026-12-27T20:01:33.716488Z"
assignees:
- "Claude Code"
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

- [x] Unit tests: the four accepted forms; refused are `..`, `.`, an empty segment, `%2e`,
      `%2f`, `\`, an upper-case host, another query, a second query parameter, `HEAD`, a
      `POST` with a query, dumb `info/refs` and `/objects/…`.
- [x] Unit tests for rights: with and without `.git`, a wildcard, wrong case refused, push
      includes read, read does not include push, `info/refs` for `git-receive-pack` needs
      push, `github.com/a*` does not match another host.
- [x] The upstream URL, parsed again with `url`, has the same host and path.
- [x] Standard gates pass.

## Implementation notes

- `src/git/request.rs`: `parse(method, raw path, query) -> Option<GitRequest>`, `GitRequest::upstream_url()` (always `https:`), `GitRequest::repo_name()` (one trailing `.git` dropped), `PREFIX`. `Service::name()` gives git's name for it.
- Path segments accept only RFC 3986 `pchar` characters that need no encoding. Beyond the plan's `%`, `\` and non-printable characters this also refuses `?`, `#`, `"`, `<`, `>`, `` ` ``, `^`, `{`, `|`, `}`, `[`, `]` and spaces, which `url` would percent-encode. That keeps the upstream path byte for byte what was checked. Plan Design and Log updated.
- The host must be `[a-z0-9.-]+` with an optional `:digits`, the only shape `[git].hosts` admits; so `user@host`, `[::1]` and upper case never parse.
- `src/git/rights.rs`: `Rights::from_client`, `Rights::allows`. An entry is its host, compared exactly, and a `policy::Pattern` for the path without a trailing `/` or `.git`. `policy::Pattern` was already `pub`, so only its doc changed.
- Tests: 10 in `git::request`, 8 in `git::rights`. The rights tests go through `parse`, so they also check that all four requests git makes agree.
- `[git]` still does nothing a user can see, so there is no changelog entry yet. Nothing calls this code until #39.