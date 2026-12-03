---
id: "1c2b4e4f-70a5-4bfa-911b-30561815578c"
number: 14
title: "M1: SDK check script, README and architecture for M1"
createdAt: "2026-12-03T20:43:51.445237Z"
updatedAt: "2026-12-03T20:43:51.445237Z"
assignees: []
categories:
- "m1"
- "docs"
priority: "medium"
order: 6
---

## Overview

Check valet with the real OpenAI Python SDK (D25), and bring the reader documentation up
to M1.

## Context

Plan: docs/plans/m1.md, section T6. Depends on #11, #12, #13.
Needs everything in M1. Decision D25; plan section "SDK check script" and choice 7. The M0 README (`README.md`) and `docs/architecture.md` (Covers: M0) are the starting point. The OpenAI Python SDK is not installed system-wide: use a throwaway venv.
Standard gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Requirements

- `scripts/sdk_check.py` as in "SDK check script"; a docstring with how to run it (`python3 -m venv …; pip install openai; python scripts/sdk_check.py`).
- `README.md`: status line → M1; `valet token new` replaces the hand-made token; `/v1/responses` (stateless: resend the conversation) and `/v1/models`; `referer`/`title`; the timeouts and what a 504 or a cut stream means; troubleshooting rows for 504 and a cut stream; the SDK check script.
- `docs/architecture.md`: *Covers* → M1; drop *(planned)* from what M1 built.

## Acceptance Criteria

- [ ] `scripts/sdk_check.py` in self-contained mode prints `ok` for all five checks (run by the agent in a throwaway venv; output in the card).
- [ ] Hand check by Karl (the exit demo): the same script in `--base-url` mode against valet with the real key prints `ok` for all five.
- [ ] README commands checked against the binary (`valet token new`, config keys).
- [ ] Standard gates pass.