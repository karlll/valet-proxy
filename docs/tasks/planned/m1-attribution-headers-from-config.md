---
id: "4e30a804-666c-4136-bdd8-5e1c8f7c4581"
number: 12
title: "M1: Attribution headers from config"
createdAt: "2026-12-03T20:43:51.265500Z"
updatedAt: "2026-12-03T20:43:51.265500Z"
assignees: []
categories:
- "m1"
- "upstream"
priority: "medium"
order: 4
---

## Overview

Let the owner name their app on OpenRouter's leaderboard and dashboard by sending
`HTTP-Referer` and `X-Title` from config, never from the client (F12, D5).

## Context

Plan: docs/plans/m1.md, section T4. Depends on #9.
Builds on `Upstream` in `src/config.rs` (deny_unknown_fields; validation errors name the key) and `forward` (T1). Decisions D5, F12 in `docs/PRD.md`; plan choice 5.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/config.rs`: `Upstream` gains `referer: Option<String>` and `title: Option<String>`; `validate()` checks `referer` is an `http(s)` URL and both are visible ASCII (key `upstream.referer` / `upstream.title`).
- `src/upstream.rs`: `forward` adds `HTTP-Referer` / `X-Title` when set.
- Out of scope: per-client values (rejected in D5).

## Acceptance Criteria

- [ ] Config tests: both keys load; `referer = "not a url"` → error naming `upstream.referer`; a `title` with a newline → error naming `upstream.title`.
- [ ] `tests/forward.rs`: with both set, upstream receives them; a client sending its own `HTTP-Referer` / `X-Title` is overridden by the config values; with neither set, neither header reaches upstream.
- [ ] The PRD's example `[upstream]` section (with `referer` and `title`) now loads.
- [ ] Standard gates pass.