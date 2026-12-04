---
id: "bdb31772-d627-4645-ba5b-edce3905ff9d"
number: 21
title: "M2: Model in the access log and JSON log format"
createdAt: "2026-12-04T20:08:02.401932Z"
updatedAt: "2026-12-04T20:08:02.401932Z"
assignees: []
categories:
- "m2"
- "logging"
priority: "medium"
order: 6
---

## Overview

Make the access log say which model each client asked for, and offer JSON lines for log
collectors (S9, D15, D31).

## Context

Plan: docs/plans/m2.md, section T6. Depends on #18 (sets `RequestedModel`).
Builds on `pipeline::access_log` in `src/pipeline.rs`, logging setup in `main()` in `src/main.rs`, `capture_logs` in `tests/common/mod.rs`, and `tests/cli.rs` (runs the binary). Decisions S9, D15, D31; plan section "Logging", choice 6.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `src/pipeline.rs`: `access_log` adds `model` from `RequestedModel` (`-` when absent).
- `src/main.rs`: load the config first, then initialise `tracing_subscriber` in the
  configured format (choice 6); `Cargo.toml`: `tracing-subscriber` feature `json`.
- Out of scope: token counts (D31); log files or rotation.

## Acceptance Criteria

- [ ] A test with captured logs: a chat call's access line has `client`, `model`, `status`, `latency_ms`; a refused model's line has `model` set too.
- [ ] `tests/cli.rs`: `valet` with `[log] format = "json"` and a test request writes lines that each parse as JSON with those fields; with `text`, lines are not JSON.
- [ ] No body text appears in any log line (the key-leak test's marker approach).
- [ ] Standard gates pass.