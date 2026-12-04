---
id: "42029920-ca69-494c-8d59-8672b288e907"
number: 22
title: "M2: Key-leak test, README and architecture for M2"
createdAt: "2026-12-04T20:08:02.492121Z"
updatedAt: "2026-12-04T21:55:50.647506Z"
assignees:
- "Claude Code"
categories:
- "m2"
- "docs"
priority: "medium"
order: 7
---

## Overview

Extend the key-leak test to M2's new responses and bring the reader documentation up to
M2.

## Context

Plan: docs/plans/m2.md, section T7. Depends on #17, #18, #19, #20, #21.
Builds on `tests/no_key_leak.rs` (20 scenarios, trace logs), `README.md` (Status: M1) and `docs/architecture.md` (Covers: M1). Exit demo: plan section "Test plan".
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `tests/no_key_leak.rs`: scenarios for 403 `origin_not_allowed` (client), 403
  `model_not_allowed`, 403 `extra_not_allowed`, 429, a filtered `/v1/models`, the 502
  `upstream_invalid_response`; JSON log format as well as text.
- `README.md`: status → M2; the client keys (`origins`, `models`, `extras`,
  `requests_per_minute`) with the PRD-style example; what each 403/429 means
  (troubleshooting rows); `[log] format`; that plugins enabled in OpenRouter's account
  settings bypass valet (D33); upgrading from M1 (`models` now required; add `origins`
  for browser clients).
- `docs/architecture.md`: *Covers* → M2; § 2 steps 6–8 no longer *(planned)*; § 4 config
  rules.

## Acceptance Criteria

- [x] `tests/no_key_leak.rs` passes with the new scenarios, in both log formats.
- [x] README examples load with the binary (as for M1).
- [x] Hand check by Karl (the exit demo, below).
- [x] Standard gates pass.

## Implementation notes

- `tests/no_key_leak.rs`: 29 scenarios (new: 403 client origin local/browser, 403 model, 403 model in `models`, 403 extra, 200 filtered `/v1/models`, 429 rate limit); each scenario's status is asserted from its name. The old "200 models" was really a 502 since #19; renamed "502 models not a list" (the `upstream_invalid_response` case). Logs captured as text and JSON at once via `common::capture_logs_text_and_json`.
- README: status M2; "What each client may do" with the PRD-style two-client example (`config::tests::readme_client_example_loads`); D33 note; "Upgrading from M1". Quick-start client gained `origins` (its token was refused from waos since #17). Both README configs run with the binary (fake key, local refusals only).
- architecture.md: Covers M2; § 2 step 8 and the access log described; § 4 lists M2's keys; § 4a the new leak scenarios.
- `upstream.rs`: policy refusal log's `refused` is a plain string, not Debug.
- Exit demo passed 2026-12-04 (Karl, real key): all five steps. Step 8's 403 first looked empty because error bodies end without a newline; `fetch -i` showed it whole.