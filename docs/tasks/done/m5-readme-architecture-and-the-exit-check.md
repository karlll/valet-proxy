---
id: "7af88c08-e3e9-4e84-ad1d-f82fb427d778"
number: 45
title: "M5: README, architecture and the exit check"
createdAt: "2026-12-27T19:38:11.960570Z"
updatedAt: "2026-12-28T19:11:19.416033Z"
assignees:
- "Claude Code"
categories:
- "m5"
- "docs"
priority: "medium"
order: 10
---

## Overview

Describe what was built, and show it on the public site.

## Context

Plan: docs/plans/m5.md, section T10 and the design parts “Test plan”, “Exit demo” and “Exit criteria”. Depends on: #42 (T7), #43 (T8), #44 (T9).
waos #180 is the waos side and has its own acceptance criteria. #179 there is git as a package; until it is done the demo uses the spike's package. Chrome's permission prompt and the demo are Karl's to do.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `README.md`: valet as one proxy for models and git; installing a binary; quick start
  with `valet init`; a git section with the settings, rights, logins (D52), what it does not
  do, and its rows in "When something doesn't work"; `git_requests_per_minute`.
  For a host with a port, the credential key has `%3A` for the `:`
  (`credential.<valet>/git/name%3Aport.helper`); git percent-encodes the path when it
  matches `credential.<url>` (found in #42).
- `docs/architecture.md`: §§ 1–4 as built, *(planned)* removed for M5. `docs/PRD.md` the
  same. `CLAUDE.md`: the introduction and the constraint. `Cargo.toml`: the description.
  `CHANGELOG.md`.
- A numbered hand-check script for Karl, for the exit demo.

## Acceptance Criteria

- [x] Every config in the README loads in a test.
- [x] Karl has confirmed the exit demo.
- [x] Standard gates pass.
## Implementation notes

- README rewritten for models and git; `tests/readme.rs` loads every TOML block. Details in docs/plans/m5.md T10.
- Release archive names carry no version, so the README can link `releases/latest/download/…` (D40).
- Memory check passed 2026-12-28: 228 MB pack through valet, at most 15.7 MB resident.
- Exit demo confirmed by Karl 2026-12-28: clone from waos, push refused by valet before any login prompt, rig alongside a clone. Pushing from waos moved to M6 (D52 changed).