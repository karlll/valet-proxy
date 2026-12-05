---
id: "c1079452-e53f-4e1d-bfbc-e00717bae2cf"
number: 25
title: "M3: Docker Desktop through host.docker.internal"
createdAt: "2026-12-05T09:56:56.604315Z"
updatedAt: "2026-12-05T09:59:26.863350Z"
assignees:
- "Claude Code"
categories:
- "m3"
- "config"
priority: "medium"
order: 1
---

## Overview

Let a Docker Desktop container call valet through `host.docker.internal`, which Docker
forwards to the Mac's loopback (spike S3, D38): a documented `hosts` entry and tests,
no new listener.

## Context

Plan: docs/plans/m3.md, section T1. Depends on: nothing.
Spike S3 (#24, `docs/spikes/s3-sandbox-reachability.md`) showed that a Docker Desktop container reaches valet's `127.0.0.1` listener as `host.docker.internal:<port>`, and that valet then answers 421 until that host is in `[[listen]].hosts` (Host check, F11; `pipeline::front` in `src/pipeline.rs`). Hosts are validated and lowercased in `Config::validate_listen` (`src/config.rs`). Decision D38: the name is not a default; the owner adds it. Existing tests to follow: `tests/host_origin.rs` (Host check), `config::tests::readme_example_loads` and `readme_client_example_loads` (README configs load).
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `README.md`: a section "From a Docker Desktop container": add
  `host.docker.internal:<port>` to `[[listen]].hosts`, restart, call
  `http://host.docker.internal:<port>/v1/…` from the container; use a client without
  `origins` (containers send no `Origin`); a container's own `127.0.0.1` is not the
  Mac's; a mounted Unix socket does not work (S3).
- `src/config.rs`: a test that `hosts = ["127.0.0.1:8080", "host.docker.internal:8080"]`
  validates and keeps both, lowercased.
- `tests/host_origin.rs`: with that `hosts`, `Host: host.docker.internal:<port>` reaches
  the token check (401 without a token) and a call with a token reaches upstream;
  without it in `hosts` the same request is 421.
- Out of scope: any default `hosts` entry (D38); other sandboxes (M4).

## Acceptance Criteria

- [x] The config test and the two `tests/host_origin.rs` cases pass.
- [x] The README's Docker example config loads (a config test, as for the quick start).
- [x] Standard gates pass.

## Implementation notes

- `README.md`: new section "From a Docker Desktop container" after "6. Call it" (`hosts` entry, a `container` client without origins, curl and SDK base URL, why not `127.0.0.1` or a mounted socket); the 421 row in "When something doesn't work" points to it.
- `src/config.rs`: `docker_host_validates_alongside_loopback` (mixed case in, lowercase out) and `readme_docker_example_loads` (the README's `[[listen]]` replaces the quick start's, its client is appended).
- `tests/common/mod.rs`: `ConfigBuilder::extra_hosts`, with `{port}` replaced by the ephemeral port.
- `tests/host_origin.rs`: `docker_host_in_hosts_reaches_the_token_check_and_upstream` (401 without token, 200 and one upstream call with it) and `docker_host_not_in_hosts_is_421` (nothing reaches upstream).
- No code change in `src/` beyond tests: validation already accepted and lowercased the name.