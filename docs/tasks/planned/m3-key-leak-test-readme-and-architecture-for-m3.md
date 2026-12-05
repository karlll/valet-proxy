---
id: "112f0b73-b387-47ea-b231-143a672994f9"
number: 30
title: "M3: Key-leak test, README and architecture for M3"
createdAt: "2026-12-05T09:56:57.072327Z"
updatedAt: "2026-12-05T09:56:57.072327Z"
assignees: []
categories:
- "m3"
- "docs"
priority: "medium"
order: 6
---

## Overview

Extend the key-leak test to reloads and bring the reader documentation up to M3.

## Context

Plan: docs/plans/m3.md, section T6, and "Test plan" (exit demo). Depends on #25, #26, #27, #28, #29.
`tests/no_key_leak.rs` (29 scenarios, logs captured as text and JSON by `common::capture_logs_text_and_json`) asserts the key in no response and no log line. `README.md` (Status: M2) and `docs/architecture.md` (Covers: M2) describe M2. Decisions D35–D38.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `tests/no_key_leak.rs`: a reload to a config with another key, and a failed reload,
  in the captured logs; a request through `Host: host.docker.internal:<port>`.
- `README.md`: status → M3; reload (what reloads, what needs a restart, `key_env` vs
  `key_file`); troubleshooting rows for `reload failed` and `needs a restart`.
- `docs/architecture.md`: *Covers* → M3; § 1 or a new section on reload and the `Live`
  snapshot; § 4 the reload rules.

## Acceptance Criteria

- [ ] `tests/no_key_leak.rs` passes with the new scenarios.
- [ ] Hand check by Karl (the exit demo, below).
- [ ] Standard gates pass.