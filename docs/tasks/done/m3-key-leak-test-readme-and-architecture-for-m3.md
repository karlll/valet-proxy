---
id: "112f0b73-b387-47ea-b231-143a672994f9"
number: 30
title: "M3: Key-leak test, README and architecture for M3"
createdAt: "2026-12-05T09:56:57.072327Z"
updatedAt: "2026-12-05T17:15:19.200607Z"
assignees:
- "Claude Code"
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

- [x] `tests/no_key_leak.rs` passes with the new scenarios.
- [x] Hand check by Karl (the exit demo, below).
- [x] Standard gates pass.

## Implementation notes

- Loading, reloading and logging on SIGHUP moved from `src/main.rs` into `AppState::reload_from_file(path)` (`src/lib.rs`), so the key-leak test runs real reloads in-process and captures their log lines; `main.rs` only calls it on SIGHUP. The log lines are unchanged.
- `tests/common/mod.rs`: `ConfigBuilder` has a `key` field (the key source line, `key_env = "VALET_TEST_KEY"` by default) and `text(addr)` (the TOML that `build` parses).
- `tests/no_key_leak.rs` now runs 33 scenarios:
  - "200 docker host" (`Host: host.docker.internal:<port>`).
  - "200 before reload", then a reload to a `key_file` holding `RELOAD_KEY`, then "200 after reload".
  - Three failed reloads: key with a control character, key file mode 0644 (unix only), and an invalid `token_sha256`. Each is checked against its own error text and for no leak.
  - "200 after failed reloads".
  - The fake upstream got `TEST_KEY` once and `RELOAD_KEY` twice. The log has `config reloaded` and `reload failed` lines in both formats, and no log line leaks either key.
- README: status M3; "Reloading the config" (what reloads, what needs a restart, a failed reload, `key_env` vs `key_file`); troubleshooting rows for `reload failed` and `needs a restart`.
- `docs/architecture.md`: Covers M3; new § 2a Reload (the `Live` snapshot, `reload_from_file`, the units); § 4 reload rules and `host.docker.internal`; § 4a the M3 scenarios.
- Found while doing this: a key pasted into the config (as `key_env`/`key_file`, or anywhere in a line that fails to parse) is echoed in error messages, which reload now writes to the log file. Pre-existing at startup. Filed as #31 with a recommendation; not changed here.
- Exit demo, 2026-12-05: Karl ran steps 1–4 (install, kickstart, SIGHUP adding a client, `[[listen]]` change warned and restarted, streamed call from a Docker Desktop container). Steps 5–7 (a stream open across a reload that removes its client, a failed reload, restore) could not be observed: the demo stream finished too quickly. Karl accepted them on the automated evidence: `tests/reload.rs` (stream by a removed client delivers every chunk and `[DONE]`; removed token 401), `tests/cli.rs` SIGHUP tests through the binary (401 after removal, `reload failed` keeps serving), and the launchd reload verified in #28. To revisit if it misbehaves in use.