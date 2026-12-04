---
id: "4e30a804-666c-4136-bdd8-5e1c8f7c4581"
number: 12
title: "M1: Attribution headers from config"
createdAt: "2026-12-03T20:43:51.265500Z"
updatedAt: "2026-12-04T19:26:04.508815Z"
assignees:
- "Claude Code"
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

- [x] Config tests: both keys load; `referer = "not a url"` → error naming `upstream.referer`; a `title` with a newline → error naming `upstream.title`.
- [x] `tests/forward.rs`: with both set, upstream receives them; a client sending its own `HTTP-Referer` / `X-Title` is overridden by the config values; with neither set, neither header reaches upstream.
- [x] The PRD's example `[upstream]` section (with `referer` and `title`) now loads.
- [x] Standard gates pass.

## Implementation notes

Done 2026-12-04. `src/config.rs`: `Upstream.referer` and `Upstream.title` (`Option<String>`); `validate_upstream` refuses an empty value, one with leading or trailing space, or any byte outside printable ASCII (0x20–0x7E, so spaces inside a title are fine), naming `upstream.referer` / `upstream.title`; `referer` must also parse as an `http(s)` URL. `src/upstream.rs`: `forward` adds `HTTP-Referer` / `X-Title` when set, on every endpoint. Config tests: `attribution_is_optional`, `referer_must_be_an_http_url`, `title_must_be_a_printable_ascii_header_value`; `prd_example_without_later_keys_loads` now includes the PRD's full `[upstream]` section. `tests/forward.rs`: `attribution_headers_come_from_config`, `config_attribution_overrides_the_clients` (exactly one value of each upstream), `attribution_is_sent_on_every_endpoint`, `without_config_no_attribution_reaches_upstream`. Test helper: `ConfigBuilder::upstream_extra`. All four gates pass. README config example and architecture § 3 updated.