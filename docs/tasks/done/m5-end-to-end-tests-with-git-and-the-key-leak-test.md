---
id: "4fd6b38a-5a00-4881-bb3a-8fc08f33737f"
number: 42
title: "M5: End-to-end tests with git, and the key-leak test"
createdAt: "2026-12-27T19:38:11.681803Z"
updatedAt: "2026-12-28T12:35:29.393700Z"
assignees:
- "Claude Code"
categories:
- "m5"
- "upstream"
priority: "high"
order: 7
---

## Overview

Show that the real git works through valet, and that no secret gets out of it.

## Context

Plan: docs/plans/m5.md, section T7 and the design parts “Test plan” and “valet init” (the git settings). Depends on: #41 (T6).
`tests/no_key_leak.rs` covers every refusal and endpoint of `/v1`, with `capture_logs_text_and_json` in `tests/common/mod.rs`. waos's stand-in `docs/spikes/git/valet.mjs` shows how to run `git http-backend`. A git login is found by scheme, host and port, hence one helper per host (D52).
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `tests/git_e2e.rs`: a fake host over `git http-backend`, and the system's `git` with its
  own `HOME`, set up with the lines `valet init` prints.
- `tests/no_key_leak.rs`: every git path and refusal, in both log formats at `trace`.

## Acceptance Criteria

- [x] Clone, fetch, push, a push refused for lack of rights, a clone of a moved
      repository, and a private repository with a login.
- [x] git's output contains valet's reason for a wrong token, an unlisted host and a
      missing right.
- [x] Two hosts, a stored login for one: the other never receives it.
- [x] The OpenRouter key is in no git response, log line or request to a git host; the
      valet token and the git login are in no log line, and the token in no request to a host.
- [x] Standard gates pass.

## Implementation notes

- `tests/common/git_host.rs`: fake host over `git http-backend` (`private/` needs a login,
  `old/` moves within the host, `away/` to another host, `silent/` never answers);
  records every request.
- `tests/git_e2e.rs`: six tests with the system's git, its own `HOME` set up by the
  `valet init` lines, two hosts. The sixth is D52's contrast: one helper for all of valet
  sends a's login to b.
- `tests/no_key_leak.rs` `git_secrets_leak_nowhere`: 30 raw requests over every git path
  and refusal, both log formats at trace; tokens and login carry searchable markers.
- Finding: git percent-encodes the path when matching `credential.<url>`, so a host with
  a port needs `credential.<valet>/git/name%3Aport.helper`. Added to #45 (README).
- Dev-dependency `tokio` gains `process`.