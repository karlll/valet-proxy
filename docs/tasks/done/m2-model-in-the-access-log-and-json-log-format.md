---
id: "bdb31772-d627-4645-ba5b-edce3905ff9d"
number: 21
title: "M2: Model in the access log and JSON log format"
createdAt: "2026-12-04T20:08:02.401932Z"
updatedAt: "2026-12-04T21:22:22.338970Z"
assignees:
- "Claude Code"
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

- [x] A test with captured logs: a chat call's access line has `client`, `model`, `status`, `latency_ms`; a refused model's line has `model` set too.
- [x] `tests/cli.rs`: `valet` with `[log] format = "json"` and a test request writes lines that each parse as JSON with those fields; with `text`, lines are not JSON.
- [x] No body text appears in any log line (the key-leak test's marker approach).
- [x] Standard gates pass.

## Implementation notes

- `upstream::forward` wraps `forward_inner`, which sets `RequestedModel` as soon as the body parses (clipped via `policy::clip`); every later response carries it, so refused models, 429s and upstream errors are logged with the model. `-` when absent.
- `main.rs`: `init_logging(config.log.format)` runs after `config::load`; JSON uses `flatten_event(true)` so fields are top-level keys.
- Tests: `tests/access_log.rs` (4 tests, captured logs, body marker), `tests/cli.rs` `json_log_format_writes_json_lines` and `text_log_format_writes_text_lines` (run the binary).
- README § 5 and architecture § 4 updated.