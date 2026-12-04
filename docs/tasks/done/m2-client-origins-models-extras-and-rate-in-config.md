---
id: "28707731-c1e6-49aa-9a5c-1b2e2f85d4e1"
number: 16
title: "M2: Client origins, models, extras and rate in config"
createdAt: "2026-12-04T20:08:01.944839Z"
updatedAt: "2026-12-04T20:11:08.257970Z"
assignees:
- "Claude Code"
categories:
- "m2"
- "config"
priority: "high"
order: 1
---

## Overview

Let each `[[client]]` carry its origins, model patterns, allowed extras and request rate,
and add the `[log]` table, all validated at startup (D7, D27, D28, D30, D31, D34).
Nothing enforces them yet.

## Context

Plan: docs/plans/m2.md, section T1. Depends on nothing.
Builds on `Client`, `Config::validate`, `validate_clients` and `check_origin` in `src/config.rs`, and `ConfigBuilder` in `tests/common/mod.rs` (its client block is the test client `test`, hash `TOKEN_SHA256`). Decisions D7, D27, D28, D30, D31, D34; plan section "Configuration". The PRD's example config is in `docs/PRD.md` ("Configuration").
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/config.rs`: `Client` gains `origins`, `models`, `extras`, `requests_per_minute`;
  new `Log` / `LogFormat` and `Config.log` (`#[serde(default)]`), as in "Configuration".
- `validate_clients`: the rules in "Configuration"; a missing `models` fails with
  `client[i].models` and the hint `models = ["*"]`.
- `tests/common/mod.rs`: `ConfigBuilder`'s client block gets `models = ["*"]`, so existing
  tests keep passing; a way to set the test client's extra lines (origins, models,
  extras, rate) for later tasks.
- The README's and the PRD's example configs load (a config test).
- Out of scope: enforcing any of it (T2–T6).

## Acceptance Criteria

- [x] Config tests: the PRD's example `[[client]]` blocks load; a client without `models` → error naming `client[0].models` with the hint; `models = []` → error; a pattern with `:` → error; a client origin missing from `[cors].origins` → error naming `client[0].origins[0]`; `extras = ["plugin:web"]` → error mentioning `web_search`; `extras = ["tool:function"]` → error; `extras = ["bogus"]` → error; `requests_per_minute = 0` → error; `[log] format = "xml"` → error.
- [x] Defaults: `origins = []`, `extras = []`, `requests_per_minute = 60`, log format `text`.
- [x] Standard gates pass.

## Implementation notes

- `src/config.rs`: `Client` gains `origins`, `models` (an `Option`, so a missing key gets its own error with the hint `models = ["*"]`), `extras` and `requests_per_minute`. `Client::model_patterns()` returns the validated list. New `Log`/`LogFormat` types and `Config.log`. Constants `DEFAULT_REQUESTS_PER_MINUTE` (60) and `MAX_REQUESTS_PER_MINUTE` (100 000). New `check_model_pattern` and `check_extra`.
- Beyond the plan: `tool:openrouter:web_search`, `tool:web_search` and `tool:web_search_preview` are refused with a hint to use `web_search`, because T3 maps those tool types to `web_search` (D28) and the entries would otherwise do nothing.
- `valet token new` (`token::client_block`) now prints `models = ["*"]` with a comment on narrowing it, and a commented `# origins` line. Without the `models` line, a pasted block would not load. `tests/cli.rs` checks that the printed block loads as a local client allowed every model.
- The config tests now read the example configs from `docs/PRD.md` and `README.md` themselves (`include_str!`), so the docs can't drift from what loads.
- README: the sample output and example config show `models`, with a paragraph on patterns and on M1 configs needing it. `architecture.md` § 4 lists the new rules. The full README rewrite is T7.
- `tests/common/mod.rs`: `ConfigBuilder.client` holds the test client's lines (default `models = ["*"]`). The second client in `tests/auth.rs` and the configs in `tests/cli.rs` gained `models`.
- 139 tests pass; clippy and fmt clean. `scripts/sdk_check.py` still prints five `ok`.