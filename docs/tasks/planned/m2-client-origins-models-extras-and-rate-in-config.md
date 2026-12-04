---
id: "28707731-c1e6-49aa-9a5c-1b2e2f85d4e1"
number: 16
title: "M2: Client origins, models, extras and rate in config"
createdAt: "2026-12-04T20:08:01.944839Z"
updatedAt: "2026-12-04T20:08:01.944839Z"
assignees: []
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

- [ ] Config tests: the PRD's example `[[client]]` blocks load; a client without `models` → error naming `client[0].models` with the hint; `models = []` → error; a pattern with `:` → error; a client origin missing from `[cors].origins` → error naming `client[0].origins[0]`; `extras = ["plugin:web"]` → error mentioning `web_search`; `extras = ["tool:function"]` → error; `extras = ["bogus"]` → error; `requests_per_minute = 0` → error; `[log] format = "xml"` → error.
- [ ] Defaults: `origins = []`, `extras = []`, `requests_per_minute = 60`, log format `text`.
- [ ] Standard gates pass.