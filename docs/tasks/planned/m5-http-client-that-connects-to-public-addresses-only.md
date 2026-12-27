---
id: "4741b69f-7fd3-497a-84c4-fa7ec7b86e8e"
number: 38
title: "M5: HTTP client that connects to public addresses only"
createdAt: "2026-12-27T19:38:11.296409Z"
updatedAt: "2026-12-27T19:38:11.296409Z"
assignees: []
categories:
- "m5"
- "upstream"
priority: "high"
order: 3
---

## Overview

A `reqwest::Client` that cannot reach the machine valet runs on or its network, whatever
DNS says (S13, D45).

## Context

Plan: docs/plans/m5.md, section T3 and the design parts “Connecting”, plan choice 3. Depends on: nothing.
`upstream::client` (`src/upstream.rs`) is the inference client: no redirects, no proxy, no compression; this is a second one beside it. `reqwest::ClientBuilder::dns_resolver` takes a `reqwest::dns::Resolve`. hyper-util connects straight to an IP address in the URL without asking the resolver, so T1 keeps addresses out of `[git].hosts`.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/git/connect.rs` as in "Design", implementing `reqwest::dns::Resolve`.
- `NotPublic` can be recognised in the error that `send()` returns.
- Out of scope: the host list, which is checked before.

## Acceptance Criteria

- [ ] Unit tests of `is_public` for every range in "Design", both ends of each, and IPv4
      inside IPv6.
- [ ] With an injected lookup: a name resolving to `127.0.0.1`, `10.0.0.1` or `::1` is
      `NotPublic`, and a listener on that address sees no connection; a mixed answer keeps
      only the public addresses.
- [ ] `HTTPS_PROXY` in the environment has no effect.
- [ ] Standard gates pass.