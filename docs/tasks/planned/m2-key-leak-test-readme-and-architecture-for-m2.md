---
id: "42029920-ca69-494c-8d59-8672b288e907"
number: 22
title: "M2: Key-leak test, README and architecture for M2"
createdAt: "2026-12-04T20:08:02.492121Z"
updatedAt: "2026-12-04T20:08:02.492121Z"
assignees: []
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

- [ ] `tests/no_key_leak.rs` passes with the new scenarios, in both log formats.
- [ ] README examples load with the binary (as for M1).
- [ ] Hand check by Karl (the exit demo, below).
- [ ] Standard gates pass.