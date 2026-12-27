---
id: "4741b69f-7fd3-497a-84c4-fa7ec7b86e8e"
number: 38
title: "M5: HTTP client that connects to public addresses only"
createdAt: "2026-12-27T19:38:11.296409Z"
updatedAt: "2026-12-27T20:10:37.243608Z"
assignees:
- "Claude Code"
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

- [x] Unit tests of `is_public` for every range in "Design", both ends of each, and IPv4
      inside IPv6.
- [x] With an injected lookup: a name resolving to `127.0.0.1`, `10.0.0.1` or `::1` is
      `NotPublic`, and a listener on that address sees no connection; a mixed answer keeps
      only the public addresses.
- [x] `HTTPS_PROXY` in the environment has no effect.
- [x] Standard gates pass.

## Implementation notes

- `src/git/connect.rs`: `client(connect_timeout)` is the relay's client: `PublicOnly` over the system resolver (`tokio::net::lookup_host`), `https_only`, rustls, no redirects, `no_proxy()`, no decompression (no compression feature is enabled in reqwest). `test_client(timeout, lookup, allow)` is `#[doc(hidden)]`, allows `http:`, and is for tests only.
- `PublicOnly` implements `reqwest::dns::Resolve`; `resolve_public(name)` keeps the public addresses in the order the lookup gave them. `Lookup` is a trait with `System` and a blanket impl for `Fn(&str) -> io::Result<Vec<IpAddr>>`, used by the tests.
- `NotPublic { host }` is boxed as itself, and `not_public(&err)` finds it in the `source()` chain of the `reqwest::Error` that `send()` returns. A lookup failure is not `NotPublic`, so #40 makes it a 502.
- `test_allow` holds `IpAddr`s, not `SocketAddr`s: the resolver sees a name, never the port. Plan Design updated.
- `is_public` refuses more than the plan listed, all failing closed: all of `0.0.0.0/8`, `3fff::/20` (the newer IPv6 documentation range), IPv6 site-local `fec0::/10`, IPv4-compatible `::/96`, local NAT64 `64:ff9b:1::/48`, discard `100::/64` and Teredo `2001::/32`. Plan Design and Log updated.
- Tests: 7 unit tests in `git::connect` (both ends of each range and the first address outside them, IPv4 in IPv6, mixed answers, lookup errors). `tests/git_connect.rs` (6) goes through `send()`: a name resolving to `127.0.0.1` or `::1` is `NotPublic` and a listener on it sees no connection; `10.0.0.1` is refused at once; a mixed answer reaches the allowed address; the real client refuses `http:` and `localhost`. `tests/git_connect_proxy.rs` is alone in its binary because it sets `HTTP(S)_PROXY`; checked to fail when `.no_proxy()` is removed.
- No changelog entry: nothing uses the client until #40.