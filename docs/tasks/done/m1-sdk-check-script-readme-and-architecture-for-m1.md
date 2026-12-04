---
id: "1c2b4e4f-70a5-4bfa-911b-30561815578c"
number: 14
title: "M1: SDK check script, README and architecture for M1"
createdAt: "2026-12-03T20:43:51.445237Z"
updatedAt: "2026-12-04T19:41:25.068806Z"
assignees:
- "Claude Code"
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

- [x] `scripts/sdk_check.py` in self-contained mode prints `ok` for all five checks (run by the agent in a throwaway venv; output in the card).
- [x] Hand check by Karl (the exit demo): the same script in `--base-url` mode against valet with the real key prints `ok` for all five.
- [x] README commands checked against the binary (`valet token new`, config keys).
- [x] Standard gates pass (except the known flaky 401 reset, #15).

## Implementation notes

- `scripts/sdk_check.py`: the fake upstream (`http.server`) accepts only its own fake key, so each passing check also shows the token was swapped. It sends OpenRouter's `: OPENROUTER PROCESSING` keep-alive comment in each stream. The token comes from `valet token new sdk-check`. If any check fails, the script prints valet's log.
- Self-contained run, Python 3.9.6, throwaway venv, `openai 2.48.0`:

```text
openai 2.48.0
building valet (cargo build) ...
ok chat
ok chat-stream
ok responses
ok responses-stream
ok models
```

  The script reports failures too: `--base-url http://127.0.0.1:9/v1` → five `FAIL … APIConnectionError`, exit 1.
- README: status → M1; an endpoints table (Responses is stateless), `curl` for `/v1/responses` and `/v1/models`, an OpenAI SDK section with the check script, and a time-limits section. Token, attribution and troubleshooting rows were already in place from #11–#13.
- README checked against the binary: the `valet token new waos` output matches; the README's config, with the printed block and `referer`/`title` uncommented, loads and serves (401 for a wrong token).
- `docs/architecture.md`: *Covers: M1*; § 4 mentions `referer`/`title`; § 4a describes the wider key-leak test.
- `tests/no_key_leak.rs` gains `200 responses`, `504 timeout` and `idle cut` (an M1 exit criterion: "the key-leak test covers the new endpoints"). 20 scenarios, no leaks.
- `cargo test`: `needs_a_token` and `each_token_authenticates_as_its_own_client` each failed once, with the #15 reset at `tests/common/mod.rs:216`; reruns passed.
- Exit demo, 2026-12-04: Karl confirmed every step (token, five `ok` against real OpenRouter, streamed Responses from waos).